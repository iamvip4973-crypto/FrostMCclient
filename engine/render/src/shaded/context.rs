//! An OpenGL context with the old names that shader packs use, next to a window that nobody sees. The graphics driver
//! compiles the packs itself this way, as it does for Minecraft.

use std::ffi::c_void;

/// Functions of old OpenGL that `glow` leaves out. The packs read what they set: `gl_Vertex`, `gl_ModelViewMatrix`, `gl_Fog`.
pub struct Old {
    pub vertex_pointer: unsafe extern "system" fn(i32, u32, i32, *const c_void),
    pub normal_pointer: unsafe extern "system" fn(u32, i32, *const c_void),
    pub color_pointer: unsafe extern "system" fn(i32, u32, i32, *const c_void),
    pub tex_coord_pointer: unsafe extern "system" fn(i32, u32, i32, *const c_void),
    pub client_active_texture: unsafe extern "system" fn(u32),
    pub enable_client_state: unsafe extern "system" fn(u32),
    pub matrix_mode: unsafe extern "system" fn(u32),
    pub load_matrix: unsafe extern "system" fn(*const f32),
    pub alpha_func: unsafe extern "system" fn(u32, f32),
    /// Not 0 when the driver has given the context up. It says so only once. Drivers before OpenGL 4.5 may lack it.
    pub reset_status: Option<unsafe extern "system" fn() -> u32>,
    pub fog: unsafe extern "system" fn(u32, *const f32),
}

pub const VERTEX_ARRAY: u32 = 0x8074;
pub const NORMAL_ARRAY: u32 = 0x8075;
pub const COLOR_ARRAY: u32 = 0x8076;
pub const TEXTURE_COORD_ARRAY: u32 = 0x8078;
pub const MODELVIEW: u32 = 0x1700;
pub const PROJECTION: u32 = 0x1701;
pub const TEXTURE_MATRIX: u32 = 0x1702;
pub const ALPHA_TEST: u32 = 0x0BC0;
pub const FOG_DENSITY: u32 = 0x0B62;
pub const FOG_START: u32 = 0x0B63;
pub const FOG_END: u32 = 0x0B64;
pub const FOG_COLOR: u32 = 0x0B66;

#[cfg(windows)]
mod system {
    use std::ffi::{CString, c_void};
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::{HMODULE, HWND};
    use windows_sys::Win32::Graphics::Gdi::{GetDC, HDC, ReleaseDC};
    use windows_sys::Win32::Graphics::OpenGL::{
        ChoosePixelFormat, HGLRC, PFD_DRAW_TO_WINDOW, PFD_SUPPORT_OPENGL, PFD_TYPE_RGBA, PIXELFORMATDESCRIPTOR, SetPixelFormat,
        wglCreateContext, wglDeleteContext, wglGetProcAddress, wglMakeCurrent,
    };
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP};

    /// The context stays current on the thread that made it. Drop it there.
    pub struct Context {
        window: HWND,
        device: HDC,
        context: HGLRC,
        library: HMODULE,
    }

    impl Context {
        pub fn new() -> Result<Self, String> {
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            // SAFETY: the class is one of Windows' own and its name ends with 0. No other pointer is needed.
            let window = unsafe {
                CreateWindowExW(0, class.as_ptr(), null(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), null_mut(), null())
            };
            if window.is_null() {
                return Err("Windows gave no window for OpenGL".into());
            }
            // From here on `drop` cleans up whatever there is.
            // SAFETY: the window is ours and was just made. The library's name ends with 0.
            let mut made = unsafe {
                Self {
                    window,
                    device: GetDC(window),
                    context: null_mut(),
                    library: LoadLibraryA(c"opengl32.dll".as_ptr().cast()),
                }
            };
            let wanted = PIXELFORMATDESCRIPTOR {
                nSize: size_of::<PIXELFORMATDESCRIPTOR>() as u16,
                nVersion: 1,
                dwFlags: PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL,
                iPixelType: PFD_TYPE_RGBA,
                cColorBits: 32,
                ..Default::default()
            };
            // SAFETY: the device belongs to the window, and `wanted` lives through both calls.
            let good = unsafe {
                let format = ChoosePixelFormat(made.device, &wanted);
                SetPixelFormat(made.device, format, &wanted) != 0
            };
            if !good {
                return Err("the graphics driver has no format for OpenGL".into());
            }
            // SAFETY: the device has a format now. This way drivers give their newest version with all old names.
            let current = unsafe {
                made.context = wglCreateContext(made.device);
                !made.context.is_null() && wglMakeCurrent(made.device, made.context) != 0
            };
            if !current {
                return Err("the graphics driver has no OpenGL".into());
            }
            made.harden();
            Ok(made)
        }

        /// Changes to a context that says when the driver has given it up. A usual one goes on with the same old picture.
        fn harden(&mut self) {
            type Create = unsafe extern "system" fn(HDC, HGLRC, *const i32) -> HGLRC;
            let create = self.find("wglCreateContextAttribsARB");
            if create.is_null() {
                return;
            }
            // Flags: robust access. Profile: with all old names. Strategy after a reset: the context is lost.
            let wanted = [0x2094, 0x4, 0x9126, 0x2, 0x8256, 0x8252, 0];
            // SAFETY: the driver's function of this name has this type, and the list ends with 0. The first context
            // stays current unless the new one takes its place.
            unsafe {
                let create = std::mem::transmute::<*const c_void, Create>(create);
                let context = create(self.device, null_mut(), wanted.as_ptr());
                if !context.is_null() && wglMakeCurrent(self.device, context) != 0 {
                    wglDeleteContext(std::mem::replace(&mut self.context, context));
                } else {
                    wglMakeCurrent(self.device, self.context);
                }
            }
        }

        pub fn find(&self, name: &str) -> *const c_void {
            let Ok(name) = CString::new(name) else { return null() };
            // SAFETY: the name ends with 0, and the library stays loaded.
            let found = unsafe { wglGetProcAddress(name.as_ptr().cast()) }.map_or(0, |f| f as usize);
            // Some drivers answer with small numbers for what they do not know.
            if !matches!(found, 0..=3 | usize::MAX) {
                return found as *const c_void;
            }
            // SAFETY: as above.
            unsafe { GetProcAddress(self.library, name.as_ptr().cast()) }.map_or(null(), |f| f as *const c_void)
        }
    }

    impl Drop for Context {
        fn drop(&mut self) {
            // SAFETY: all of them are ours and are not used again. Nothing happens for those that are missing.
            unsafe {
                wglMakeCurrent(null_mut(), null_mut());
                if !self.context.is_null() {
                    wglDeleteContext(self.context);
                }
                ReleaseDC(self.window, self.device);
                DestroyWindow(self.window);
            }
        }
    }
}

#[cfg(not(windows))]
mod system {
    use std::ffi::c_void;

    pub struct Context;

    impl Context {
        // shortcut: only on Windows, as long as Frost itself is made for nothing else.
        pub fn new() -> Result<Self, String> {
            Err("shader packs work only on Windows so far".into())
        }

        pub fn find(&self, _: &str) -> *const c_void {
            std::ptr::null()
        }
    }
}

pub use system::Context;

impl Old {
    pub fn load(context: &Context) -> Result<Self, String> {
        macro_rules! find {
            ($name:literal) => {{
                let found = context.find($name);
                if found.is_null() {
                    return Err(format!("the graphics driver has no {}", $name));
                }
                // SAFETY: the driver's function of this name has the type of the field, which OpenGL's registry fixes.
                #[allow(clippy::missing_transmute_annotations, reason = "the field says the type")]
                unsafe {
                    std::mem::transmute(found)
                }
            }};
        }
        let reset_status = context.find("glGetGraphicsResetStatus");
        Ok(Self {
            // SAFETY: as above. Nothing found becomes `None`.
            reset_status: unsafe {
                std::mem::transmute::<*const c_void, Option<unsafe extern "system" fn() -> u32>>(reset_status)
            },
            vertex_pointer: find!("glVertexPointer"),
            normal_pointer: find!("glNormalPointer"),
            color_pointer: find!("glColorPointer"),
            tex_coord_pointer: find!("glTexCoordPointer"),
            client_active_texture: find!("glClientActiveTexture"),
            enable_client_state: find!("glEnableClientState"),
            matrix_mode: find!("glMatrixMode"),
            load_matrix: find!("glLoadMatrixf"),
            alpha_func: find!("glAlphaFunc"),
            fog: find!("glFogfv"),
        })
    }
}
