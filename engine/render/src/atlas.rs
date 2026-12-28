//! One large picture for everything that is not a block: mobs, interface, letters, particles, sun and moon.

use std::collections::HashMap;

use frost_assets::Image;

pub(crate) const SIZE: u32 = 2048;
/// Larger pictures of resource packs are made smaller, so that they leave room for others.
const LARGEST: usize = 1024;

/// A place in the atlas, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    /// Size as Minecraft has the picture.
    pub width: f32,
    pub height: f32,
    /// How many pixels a resource pack has for one of Minecraft's.
    pub zoom: f32,
}

impl Rect {
    /// A part, in pixels from the upper left corner.
    pub fn part(self, x: f32, y: f32, width: f32, height: f32) -> Self {
        Self { x: self.x + x * self.zoom, y: self.y + y * self.zoom, width, height, ..self }
    }

    /// Upper left, lower left, lower right, upper right.
    pub fn corners(self) -> [[f32; 2]; 4] {
        let (right, bottom) = (self.x + self.width * self.zoom, self.y + self.height * self.zoom);
        [[self.x, self.y], [self.x, bottom], [right, bottom], [right, self.y]]
    }
}

/// Rows of pictures of about the same height.
#[derive(Debug, Default)]
struct Shelves {
    /// Top, height and used width.
    rows: Vec<[u32; 3]>,
    used: u32,
}

impl Shelves {
    fn place(&mut self, width: u32, height: u32) -> Option<[u32; 2]> {
        let fits = |row: &&mut [u32; 3]| row[1] >= height && row[1] <= height * 2 && row[2] + width <= SIZE;
        if let Some(row) = self.rows.iter_mut().filter(fits).min_by_key(|r| r[1]) {
            row[2] += width;
            return Some([row[2] - width, row[0]]);
        }
        let top = self.used;
        if top + height > SIZE || width > SIZE {
            return None;
        }
        self.used += height;
        self.rows.push([top, height, width]);
        Some([0, top])
    }
}

pub struct Atlas {
    queue: wgpu::Queue,
    pub(crate) texture: wgpu::Texture,
    shelves: Shelves,
    /// `None` for pictures that do not exist, so that nobody looks for them again.
    places: HashMap<String, Option<Rect>>,
    full: bool,
    /// What was added, for a shader pack's own copy. `None` if there is none.
    pub(crate) news: Option<Vec<([u32; 2], Image)>>,
    /// Grows when everything moves.
    pub generation: u32,
}

impl Atlas {
    pub(crate) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("atlas"),
            size: wgpu::Extent3d { width: SIZE, height: SIZE, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let mut atlas = Self {
            queue: queue.clone(),
            texture,
            shelves: Shelves::default(),
            places: HashMap::new(),
            full: false,
            news: None,
            generation: 0,
        };
        atlas.clear();
        atlas
    }

    fn clear(&mut self) {
        (self.shelves, self.full) = (Shelves::default(), false);
        self.places.clear();
        self.generation += 1;
        // The first place is white, for plain colours.
        let white = Image { width: 2, height: 2, rgba: vec![[255; 4]; 4] };
        self.get("", || Some(white));
    }

    /// From now on everything that is added is kept in `news` too.
    pub(crate) fn listen(&mut self) {
        self.news = Some(Vec::new());
        self.clear();
    }

    /// Call between frames. A full atlas starts again with what the next frame needs.
    pub(crate) fn tidy(&mut self) {
        if self.full {
            self.clear();
        }
    }

    /// One white pixel.
    pub const WHITE: Rect = Rect { x: 0.5, y: 0.5, width: 0.5, height: 0.5, zoom: 1.0 };

    pub fn get(&mut self, name: &str, load: impl FnOnce() -> Option<Image>) -> Option<Rect> {
        self.get_fine(name, || load().map(|i| (i, 1.0)))
    }

    /// The same for a picture that may have more pixels than Minecraft's: how many times as many in a row.
    pub fn get_fine(&mut self, name: &str, load: impl FnOnce() -> Option<(Image, f32)>) -> Option<Rect> {
        if let Some(place) = self.places.get(name) {
            return *place;
        }
        let mut image = load();
        while let Some((large, zoom)) = image.as_ref().filter(|(i, _)| i.width.max(i.height) > LARGEST) {
            image = Some((large.halved(), zoom / 2.0));
        }
        let (image, zoom) = image.unzip();
        let zoom = zoom.unwrap_or(1.0);
        let place = image.as_ref().and_then(|image| {
            // One free pixel between neighbours.
            let place = self.shelves.place(image.width as u32 + 1, image.height as u32 + 1);
            self.full |= place.is_none();
            place
        });
        let place = place.zip(image).map(|([x, y], image)| {
            self.write([x, y], &image);
            Rect { x: x as f32, y: y as f32, width: image.width as f32 / zoom, height: image.height as f32 / zoom, zoom }
        });
        self.places.insert(name.to_owned(), place);
        place
    }

    /// Replaces a picture by another of the same size.
    pub fn replace(&mut self, place: Rect, image: &Image) {
        if (image.width as f32, image.height as f32) == (place.width, place.height) {
            self.write([place.x as u32, place.y as u32], image);
        }
    }

    fn write(&mut self, [x, y]: [u32; 2], image: &Image) {
        if let Some(news) = &mut self.news {
            news.push(([x, y], image.clone()));
        }
        let size = wgpu::Extent3d { width: image.width as u32, height: image.height as u32, depth_or_array_layers: 1 };
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { origin: wgpu::Origin3d { x, y, z: 0 }, ..self.texture.as_image_copy() },
            bytemuck::cast_slice(&image.rgba),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size.width * 4), rows_per_image: None },
            size,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_do_not_overlap() {
        let mut shelves = Shelves::default();
        let mut places = Vec::new();
        for i in 0..400 {
            let size = [9 + i * 37 % 120, 9 + i * 53 % 90];
            if let Some(at) = shelves.place(size[0], size[1]) {
                places.push((at, size));
            }
        }
        assert!(places.len() > 300);
        for (i, (a, sa)) in places.iter().enumerate() {
            assert!((0..2).all(|k| a[k] + sa[k] <= SIZE));
            for (b, sb) in &places[..i] {
                assert!((0..2).any(|k| a[k] + sa[k] <= b[k] || b[k] + sb[k] <= a[k]), "{a:?} {b:?}");
            }
        }
    }
}
