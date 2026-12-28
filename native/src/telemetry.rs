//! CPU and memory counters of this process and this PC. Pure Rust, no JNI types.
//!
//! Values are raw and cumulative, so nothing is stored here; Java turns two readings into a
//! load. Only Windows is implemented, the one platform Frost ships for. Elsewhere [`read`]
//! returns `None` and Java uses the JVM's own counters.

/// Number of values in a [`read`] result. Part of the JNI contract.
pub const FIELD_COUNT: usize = 7;

/// `[process CPU ns, busy CPU ns of all processors, total CPU ns of all processors,
/// working set, private bytes, total physical memory, available physical memory]`
pub type Counters = [i64; FIELD_COUNT];

#[cfg(windows)]
pub fn read() -> std::io::Result<Option<Counters>> {
    windows::read().map(Some)
}

#[cfg(not(windows))]
pub fn read() -> std::io::Result<Option<Counters>> {
    Ok(None)
}

/// Processor name from the CPU itself, or an empty string if it does not tell.
#[cfg(target_arch = "x86_64")]
#[must_use]
pub fn cpu_name() -> String {
    use std::arch::x86_64::__cpuid;

    const BRAND: std::ops::RangeInclusive<u32> = 0x8000_0002..=0x8000_0004;
    if __cpuid(0x8000_0000).eax < *BRAND.end() {
        return String::new();
    }
    let bytes: Vec<u8> = BRAND
        .flat_map(|leaf| {
            let part = __cpuid(leaf);
            [part.eax, part.ebx, part.ecx, part.edx]
        })
        .flat_map(u32::to_le_bytes)
        .take_while(|&byte| byte != 0)
        .collect();
    String::from_utf8_lossy(&bytes).trim().to_owned()
}

#[cfg(not(target_arch = "x86_64"))]
#[must_use]
pub fn cpu_name() -> String {
    String::new()
}

#[cfg(windows)]
mod windows {
    use std::io::{Error, Result};
    use std::mem::size_of;

    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetProcessTimes, GetSystemTimes,
    };

    pub fn read() -> Result<super::Counters> {
        let (mut created, mut exited) = (FILETIME::default(), FILETIME::default());
        let (mut kernel, mut user) = (FILETIME::default(), FILETIME::default());
        // SAFETY: GetCurrentProcess returns a constant pseudo handle that needs no closing.
        let process = unsafe { GetCurrentProcess() };
        // SAFETY: all four pointers are valid, writable FILETIMEs that outlive the call.
        check(unsafe {
            GetProcessTimes(
                process,
                &raw mut created,
                &raw mut exited,
                &raw mut kernel,
                &raw mut user,
            )
        })?;
        let process_nanos = nanos(kernel) + nanos(user);

        let mut idle = FILETIME::default();
        // SAFETY: all three pointers are valid, writable FILETIMEs that outlive the call.
        check(unsafe { GetSystemTimes(&raw mut idle, &raw mut kernel, &raw mut user) })?;
        // Windows counts idle time as kernel time.
        let total = nanos(kernel) + nanos(user);

        let mut memory = PROCESS_MEMORY_COUNTERS_EX::default();
        let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        // SAFETY: the function accepts the EX structure through this pointer type when `size`
        // says so (documented), and writes at most `size` bytes.
        check(unsafe {
            GetProcessMemoryInfo(
                process,
                (&raw mut memory).cast::<PROCESS_MEMORY_COUNTERS>(),
                size,
            )
        })?;

        let mut system = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // SAFETY: the pointer is valid and dwLength holds the size of the structure.
        check(unsafe { GlobalMemoryStatusEx(&raw mut system) })?;

        Ok([
            process_nanos,
            total - nanos(idle),
            total,
            memory.WorkingSetSize.cast_signed() as i64,
            memory.PrivateUsage.cast_signed() as i64,
            system.ullTotalPhys.cast_signed(),
            system.ullAvailPhys.cast_signed(),
        ])
    }

    fn check(result: i32) -> Result<()> {
        if result == 0 {
            Err(Error::last_os_error())
        } else {
            Ok(())
        }
    }

    /// FILETIME durations count 100 ns steps. 64 bits of nanoseconds last 292 years.
    fn nanos(time: FILETIME) -> i64 {
        ((i64::from(time.dwHighDateTime) << 32) | i64::from(time.dwLowDateTime)) * 100
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)]
    fn counters_are_plausible_and_move_forward() {
        let first = read().unwrap().unwrap();
        let start = std::time::Instant::now();
        let mut value = 1_u64;
        while start.elapsed().as_millis() < 100 {
            value = std::hint::black_box(value.wrapping_mul(31));
        }
        let second = read().unwrap().unwrap();
        assert!(second[0] > first[0], "100 ms of work must use CPU time");
        assert!(second[2] > first[2]);
        assert!((0..=second[2]).contains(&second[1]));
        assert!(second[3] > 0 && second[4] > 0);
        assert!(second[6] > 0 && second[6] <= second[5]);
    }

    #[test]
    #[cfg(target_arch = "x86_64")]
    fn cpu_name_is_text() {
        assert!(cpu_name().chars().all(|c| !c.is_control()));
    }
}
