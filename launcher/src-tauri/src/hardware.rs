//! Reads what this PC is made of. Values that cannot be read reliably are None.

use serde::Serialize;
use sysinfo::{CpuRefreshKind, MemoryRefreshKind, RefreshKind, System};

use crate::error::{AppError, Result};

#[derive(Debug, Serialize)]
pub struct Hardware {
    pub cpu: Cpu,
    pub gpus: Vec<Gpu>,
    pub memory_total_mb: u32,
    pub memory_available_mb: u32,
    pub os: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Cpu {
    pub name: Option<String>,
    pub cores: Option<usize>,
    pub threads: usize,
}

#[derive(Debug, Serialize)]
pub struct Gpu {
    pub name: String,
    /// Memory on the graphics card itself. Integrated graphics reserve very little and
    /// borrow the rest from system memory.
    pub dedicated_mb: u64,
    pub shared_mb: u64,
}

const MB: u64 = 1024 * 1024;

fn system(kind: RefreshKind) -> Result<System> {
    let memory = MemoryRefreshKind::nothing().with_ram();
    System::new_with_specifics(kind.with_memory(memory)).map_err(|error| {
        AppError::Unavailable(format!("Could not read this PC's hardware: {error}"))
    })
}

pub fn total_memory_mb() -> Result<u32> {
    Ok((system(RefreshKind::nothing())?.total_memory() / MB) as u32)
}

pub fn read() -> Result<Hardware> {
    let system = system(RefreshKind::nothing().with_cpu(CpuRefreshKind::nothing()))?;
    let name = system
        .cpus()
        .first()
        .map(|cpu| cpu.brand().trim().to_owned())
        .filter(|name| !name.is_empty());
    Ok(Hardware {
        cpu: Cpu {
            name,
            cores: System::physical_core_count().ok(),
            threads: system.cpus().len(),
        },
        gpus: gpus(),
        memory_total_mb: (system.total_memory() / MB) as u32,
        memory_available_mb: (system.available_memory() / MB) as u32,
        os: System::long_os_version().ok(),
    })
}

/// Free bytes on the drive that holds this folder. None when Windows doesn't say.
#[cfg(windows)]
pub fn free_space(folder: &std::path::Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows::core::PCWSTR;

    let name: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    // SAFETY: `name` ends with a zero and outlives the call, and `free` is a valid place
    // for the one value that is asked for.
    unsafe { GetDiskFreeSpaceExW(PCWSTR(name.as_ptr()), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

#[cfg(not(windows))]
pub fn free_space(_: &std::path::Path) -> Option<u64> {
    None
}

#[cfg(windows)]
fn gpus() -> Vec<Gpu> {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1,
    };

    // SAFETY: plain DXGI enumeration. The factory and adapters are reference counted by
    // the windows crate and do not outlive this function.
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
            log::warn!("DXGI is not available, the GPU stays unknown");
            return Vec::new();
        };
        (0..)
            .map_while(|index| factory.EnumAdapters1(index).ok())
            .filter_map(|adapter| adapter.GetDesc1().ok())
            .filter(|desc| desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0)
            .map(|desc| Gpu {
                name: String::from_utf16_lossy(&desc.Description)
                    .trim_end_matches('\0')
                    .trim()
                    .to_owned(),
                dedicated_mb: desc.DedicatedVideoMemory as u64 / MB,
                shared_mb: desc.SharedSystemMemory as u64 / MB,
            })
            .collect()
    }
}

#[cfg(not(windows))]
fn gpus() -> Vec<Gpu> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_plausible_values() {
        let hardware = read().unwrap();
        assert!(hardware.memory_total_mb > 512);
        assert!(hardware.memory_available_mb <= hardware.memory_total_mb);
        assert_eq!(hardware.memory_total_mb, total_memory_mb().unwrap());
        assert!(hardware.cpu.threads >= 1);
        if cfg!(windows) {
            assert!(free_space(&std::env::temp_dir()).is_some());
        }
    }
}
