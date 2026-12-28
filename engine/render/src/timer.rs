//! How long the graphics card works on a frame. Only while somebody wants to know.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

const FREE: u8 = 0;
const ASKED: u8 = 1;
const READY: u8 = 2;
const FAILED: u8 = 3;

pub struct Timer {
    /// Not on every graphics card.
    parts: Option<Parts>,
    /// Nanoseconds of one step of its clock.
    step: f32,
    pub wanted: bool,
    /// Milliseconds, the mean of the last frames that were measured.
    pub time: Option<f32>,
}

struct Parts {
    marks: wgpu::QuerySet,
    resolved: wgpu::Buffer,
    read: wgpu::Buffer,
    state: Arc<AtomicU8>,
}

impl Timer {
    pub(crate) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let parts = device.features().contains(wgpu::Features::TIMESTAMP_QUERY).then(|| {
            let buffer = |usage| {
                device.create_buffer(&wgpu::BufferDescriptor { label: Some("timer"), size: 16, usage, mapped_at_creation: false })
            };
            Parts {
                marks: device.create_query_set(&wgpu::QuerySetDescriptor {
                    label: Some("timer"),
                    ty: wgpu::QueryType::Timestamp,
                    count: 2,
                }),
                resolved: buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
                read: buffer(wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ),
                state: Arc::default(),
            }
        });
        Self { parts, step: queue.get_timestamp_period(), wanted: false, time: None }
    }

    /// Before a frame: takes the last answer, and tells whether this frame is measured. An answer takes a few frames.
    pub(crate) fn start(&mut self) -> bool {
        if !self.wanted {
            self.time = None;
        }
        let Some(parts) = &self.parts else { return false };
        match parts.state.load(Ordering::Acquire) {
            READY => {
                if let Ok(data) = parts.read.slice(..).get_mapped_range() {
                    let [from, to] = [0, 8].map(|i| u64::from_le_bytes(std::array::from_fn(|n| data[i + n])));
                    // The clock may start again.
                    if to > from {
                        let new = (to - from) as f32 * self.step / 1e6;
                        self.time = Some(self.time.map_or(new, |old| old + (new - old) * 0.1));
                    }
                }
                parts.read.unmap();
                parts.state.store(FREE, Ordering::Release);
            }
            FAILED => parts.state.store(FREE, Ordering::Release),
            _ => {}
        }
        self.wanted && parts.state.load(Ordering::Acquire) == FREE
    }

    /// The first pass writes the first mark, the last one the second.
    pub(crate) fn mark(&self, measured: bool, last: bool) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
        let parts = self.parts.as_ref().filter(|_| measured)?;
        Some(wgpu::RenderPassTimestampWrites {
            query_set: &parts.marks,
            beginning_of_pass_write_index: (!last).then_some(0),
            end_of_pass_write_index: last.then_some(1),
        })
    }

    pub(crate) fn finish(&self, encoder: &mut wgpu::CommandEncoder) {
        if let Some(parts) = &self.parts {
            encoder.resolve_query_set(&parts.marks, 0..2, &parts.resolved, 0);
            encoder.copy_buffer_to_buffer(&parts.resolved, 0, &parts.read, 0, 16);
        }
    }

    pub(crate) fn ask(&self) {
        if let Some(parts) = &self.parts {
            parts.state.store(ASKED, Ordering::Release);
            let state = Arc::clone(&parts.state);
            parts.read.slice(..).map_async(wgpu::MapMode::Read, move |result| {
                state.store(if result.is_ok() { READY } else { FAILED }, Ordering::Release);
            });
        }
    }
}
