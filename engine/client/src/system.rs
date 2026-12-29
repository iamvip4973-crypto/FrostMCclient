//! What the computer does for the game: opening addresses, the clipboard, the time, and how much of it Frost uses.

use std::time::Duration;

/// Of this process.
#[derive(Clone, Copy, Debug)]
pub struct Usage {
    /// Time that all processors have worked for it.
    pub busy: Duration,
    /// Bytes of the computer's memory.
    pub memory: u64,
}

/// The thread that draws goes before those that prepare terrain and before the server of an own world. Otherwise it
/// waits up to a few hundredths of a second for a free processor, which the player sees.
pub fn go_first() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL};
        // SAFETY: the handle always means the thread that asks. If Windows refuses, everything stays as it was.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
    }
}

/// While Frost gets a shader pack ready it does not answer for some seconds. Windows would offer to close it.
pub fn take_time() {
    #[cfg(windows)]
    // SAFETY: it only changes how Windows treats this program's windows.
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::DisableProcessWindowsGhosting();
    }
}

/// The opposite, for threads that make land: everything the player sees now goes before it.
pub fn go_last() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST};
        // SAFETY: as above.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST) };
    }
}

/// A small window with something important, for when Frost cannot open its own.
pub fn tell(text: &str) {
    eprintln!("{text}");
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MessageBoxW};
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        // SAFETY: both texts end with a zero and live until the player closes the window.
        unsafe {
            MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide("Frost Client").as_ptr(), MB_OK | MB_ICONINFORMATION)
        };
    }
}

/// Year, month, day, hour, minute and second, where the player is.
#[cfg(windows)]
pub fn now() -> [u32; 6] {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    let mut time = SYSTEMTIME::default();
    // SAFETY: the pointer is valid and writable for the whole call.
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&raw mut time) };
    [time.wYear, time.wMonth, time.wDay, time.wHour, time.wMinute, time.wSecond].map(u32::from)
}

/// shortcut: the time of Greenwich, because the standard library does not know the local one. Frost is for Windows so far.
#[cfg(not(windows))]
pub fn now() -> [u32; 6] {
    let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let [year, month, day] = crate::sky::date(seconds / 86400).map(|v| v as u32);
    [year, month, day, (seconds / 3600 % 24) as u32, (seconds / 60 % 60) as u32, (seconds % 60) as u32]
}

/// The name and port that the SRV record of a server's name points to. Not for addresses that are numbers.
#[cfg(windows)]
pub fn pointed_to(host: &str) -> Option<(String, u16)> {
    use windows_sys::Win32::NetworkManagement::Dns::{
        DNS_QUERY_STANDARD, DNS_RECORDA, DNS_TYPE_SRV, DnsFree, DnsFreeRecordList, DnsQuery_W,
    };
    if host.parse::<std::net::IpAddr>().is_ok() || !host.contains('.') {
        return None;
    }
    let name: Vec<u16> = format!("_minecraft._tcp.{host}").encode_utf16().chain([0]).collect();
    let mut records: *mut DNS_RECORDA = std::ptr::null_mut();
    let none = std::ptr::null_mut();
    // SAFETY: the name ends with a zero, and the list is written to a valid pointer.
    let wrong = unsafe { DnsQuery_W(name.as_ptr(), DNS_TYPE_SRV, DNS_QUERY_STANDARD, none, &raw mut records, none.cast()) };
    if wrong != 0 {
        return None;
    }
    let mut best: Option<(u16, String, u16)> = None;
    let mut next = records;
    // SAFETY: Windows gives a list that ends with null. The part of `Data` for this type is `SRV`, its name wide and ended by zero.
    while let Some(record) = unsafe { next.as_ref() } {
        next = record.pNext;
        if record.wType != DNS_TYPE_SRV {
            continue;
        }
        // SAFETY: as above.
        let (srv, target) = unsafe {
            let srv = record.Data.Srv;
            let start = srv.pNameTarget.cast::<u16>();
            let length = (0..256).take_while(|i| *start.add(*i) != 0).count();
            (srv, String::from_utf16_lossy(std::slice::from_raw_parts(start, length)))
        };
        // shortcut: the first of the most wanted ones, without the weights that spread players over several.
        if best.as_ref().is_none_or(|b| srv.wPriority < b.0) && !target.is_empty() && srv.wPort != 0 {
            best = Some((srv.wPriority, target, srv.wPort));
        }
    }
    // SAFETY: the list came from `DnsQuery_W` and is not used any more.
    unsafe { DnsFree(records.cast(), DnsFreeRecordList) };
    best.map(|(_, name, port)| (name, port))
}

/// shortcut: the standard library cannot ask for these records. Frost is for Windows so far.
#[cfg(not(windows))]
pub fn pointed_to(_host: &str) -> Option<(String, u16)> {
    None
}

#[cfg(windows)]
pub fn usage() -> Option<Usage> {
    // SAFETY: gives a constant that stands for this process and needs no closing.
    unsafe { usage_of_handle(windows_sys::Win32::System::Threading::GetCurrentProcess()) }
}

/// # Safety
/// The handle must be open.
#[cfg(windows)]
unsafe fn usage_of_handle(process: windows_sys::Win32::Foundation::HANDLE) -> Option<Usage> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetProcessTimes;

    let [mut created, mut ended, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: all four pointers are valid and writable for the whole call.
    let timed = unsafe { GetProcessTimes(process, &raw mut created, &raw mut ended, &raw mut kernel, &raw mut user) };
    let mut memory = PROCESS_MEMORY_COUNTERS::default();
    let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    // SAFETY: writes at most `size` bytes to a structure of that size.
    let counted = unsafe { GetProcessMemoryInfo(process, &raw mut memory, size) };
    if timed == 0 || counted == 0 {
        return None;
    }
    // Steps of 100 nanoseconds.
    let nanos = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)) * 100;
    Some(Usage { busy: Duration::from_nanos(nanos(kernel) + nanos(user)), memory: memory.WorkingSetSize as u64 })
}

#[cfg(not(windows))]
pub fn usage() -> Option<Usage> {
    None
}

/// The same of another program that Frost has started.
#[cfg(windows)]
pub fn usage_of(process: u32) -> Option<Usage> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    // SAFETY: takes only numbers.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process) };
    if handle.is_null() {
        return None;
    }
    // SAFETY: the handle is open.
    let usage = unsafe { usage_of_handle(handle) };
    // SAFETY: opened above and not used afterwards.
    unsafe { CloseHandle(handle) };
    usage
}

#[cfg(not(windows))]
pub fn usage_of(_process: u32) -> Option<Usage> {
    None
}

/// Opens a web address in the browser. Only http and https, because servers send these.
pub fn open_link(address: &str) {
    let safe = (address.starts_with("https://") || address.starts_with("http://"))
        && address.chars().all(|c| c.is_ascii_graphic() && !matches!(c, '"' | '\'' | '`' | '<' | '>' | '\\' | '^' | '|'));
    if !safe {
        return;
    }
    let (program, first) = if cfg!(windows) {
        ("rundll32", Some("url.dll,FileProtocolHandler"))
    } else if cfg!(target_os = "macos") {
        ("open", None)
    } else {
        ("xdg-open", None)
    };
    if let Err(error) = std::process::Command::new(program).args(first).arg(address).spawn() {
        eprintln!("{program}: {error}");
    }
}

/// Shows a folder of Frost's own in the file manager.
pub fn open_folder(folder: &std::path::Path) -> Result<(), String> {
    let folder = std::path::absolute(folder).map_err(|e| e.to_string())?;
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program).arg(folder).spawn().map(drop).map_err(|e| format!("{program}: {e}"))
}

/// Java would open a window of its own. If it is `behind`, Frost's threads go first when the processor is busy.
pub fn hide_window(command: &mut std::process::Command, behind: bool) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW};
        let priority = if behind { BELOW_NORMAL_PRIORITY_CLASS } else { 0 };
        std::os::windows::process::CommandExt::creation_flags(command, CREATE_NO_WINDOW | priority);
    }
    #[cfg(not(windows))]
    let _ = (command, behind);
}

/// Puts a folder into the recycle bin.
#[cfg(windows)]
pub fn discard(folder: &std::path::Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW, SHFileOperationW,
    };
    let path = std::path::absolute(folder).map_err(|e| e.to_string())?;
    // A list of paths that ends with an empty one.
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
    let mut order = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: path.as_ptr(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16,
        ..Default::default()
    };
    // SAFETY: `path` lives longer than the call and ends with two zeros. The other pointers are null, which is allowed.
    let result = unsafe { SHFileOperationW(&raw mut order) };
    if result == 0 && order.fAnyOperationsAborted == 0 { Ok(()) } else { Err(format!("Windows could not remove it ({result}).")) }
}

#[cfg(not(windows))]
pub fn discard(folder: &std::path::Path) -> Result<(), String> {
    std::fs::remove_dir_all(folder).map_err(|e| e.to_string())
}

pub fn copy(text: &str) {
    if let Err(error) = arboard::Clipboard::new().and_then(|mut c| c.set_text(text)) {
        eprintln!("clipboard: {error}");
    }
}

pub fn pasted() -> Option<String> {
    arboard::Clipboard::new().and_then(|mut c| c.get_text()).ok()
}

/// Milliseconds since 1970.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_and_usage_are_possible() {
        let [year, month, day, hour, minute, second] = now();
        assert!(year >= 2026);
        assert!((1..=12).contains(&month) && (1..=31).contains(&day) && hour < 24 && minute < 60 && second < 61);
        if cfg!(windows) {
            assert!(usage().unwrap().memory > 100_000);
            assert!(usage_of(std::process::id()).unwrap().memory > 100_000);
        }
    }
}
