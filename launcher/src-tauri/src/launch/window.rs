//! The game's window, found by its process.

#[cfg(windows)]
mod system {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
    };
    use windows::core::BOOL;

    struct Search {
        pid: u32,
        found: Vec<HWND>,
    }

    unsafe extern "system" fn visit(window: HWND, search: LPARAM) -> BOOL {
        // SAFETY: `search` is the pointer `visible` passes to EnumWindows, which only calls
        // this function before it returns.
        let search = unsafe { &mut *(search.0 as *mut Search) };
        let mut pid = 0;
        // SAFETY: `window` comes from Windows and `pid` outlives the call.
        unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
        // SAFETY: any window handle may be passed, even of a closed window.
        if pid == search.pid && unsafe { IsWindowVisible(window) }.as_bool() {
            search.found.push(window);
        }
        true.into()
    }

    fn visible(pid: u32) -> Vec<HWND> {
        let mut search = Search {
            pid,
            found: Vec::new(),
        };
        let pointer = LPARAM(&raw mut search as isize);
        // SAFETY: `visit` has the right signature and `search` lives until the call returns.
        if let Err(error) = unsafe { EnumWindows(Some(visit), pointer) } {
            log::warn!("could not list windows: {error}");
        }
        search.found
    }

    pub fn exists(pid: u32) -> bool {
        !visible(pid).is_empty()
    }

    pub fn close(pid: u32) -> bool {
        let mut asked = false;
        for window in visible(pid) {
            // SAFETY: posting to a window that is gone by now only returns an error.
            let sent = unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
            asked |= sent.is_ok();
        }
        asked
    }
}

#[cfg(not(windows))]
mod system {
    pub fn exists(_: u32) -> bool {
        true
    }

    pub fn close(_: u32) -> bool {
        false
    }
}

/// Whether the process shows a window.
pub fn exists(pid: u32) -> bool {
    system::exists(pid)
}

/// Does what a click on the window's close button does: the game saves its world and ends.
/// Returns false if there is no window to close.
pub fn close(pid: u32) -> bool {
    system::close(pid)
}
