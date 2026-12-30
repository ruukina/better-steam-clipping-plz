//! The OpenGL surface mpv draws the video on.
//!
//! Calls libmpv directly, because the `RenderContext` of `libmpv2` cannot tell mpv which GPU the
//! screen uses.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr::null_mut;

use libmpv2::Mpv;
use libmpv2_sys as sys;

/// Looks up the address of an OpenGL function.
pub type Loader = dyn Fn(&CStr) -> *const c_void + Send + Sync;

type Callback = Box<dyn Fn() + Send>;

pub struct RenderContext {
    context: *mut sys::mpv_render_context,
    // mpv calls this by address, so it is boxed once more to keep it in place.
    _callback: Box<Callback>,
    #[cfg(target_os = "linux")]
    _gpu: Option<std::fs::File>,
}

impl RenderContext {
    /// Connects to the current OpenGL context. `callback` is called when mpv has a new frame ready.
    ///
    /// The same OpenGL context must also be current for every later call.
    pub fn new(
        mpv: &'static Mpv,
        loader: &Loader,
        callback: impl Fn() + Send + 'static,
    ) -> Result<Self, String> {
        let mut init = sys::mpv_opengl_init_params {
            get_proc_address: Some(get_proc_address),
            get_proc_address_ctx: (&raw const loader) as *mut c_void,
        };
        let mut params = vec![
            sys::mpv_render_param {
                type_: sys::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE,
                data: sys::MPV_RENDER_API_TYPE_OPENGL.as_ptr() as *mut c_void,
            },
            sys::mpv_render_param {
                type_: sys::mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
                data: (&raw mut init).cast(),
            },
        ];

        #[cfg(target_os = "linux")]
        let gpu = gpu::open(loader);
        #[cfg(target_os = "linux")]
        let mut drm = sys::mpv_opengl_drm_params_v2 {
            fd: -1,
            crtc_id: -1,
            connector_id: -1,
            atomic_request_ptr: null_mut(),
            render_fd: gpu.as_ref().map_or(-1, std::os::fd::AsRawFd::as_raw_fd),
        };
        #[cfg(target_os = "linux")]
        if gpu.is_some() {
            params.push(sys::mpv_render_param {
                type_: sys::mpv_render_param_type_MPV_RENDER_PARAM_DRM_DISPLAY_V2,
                data: (&raw mut drm).cast(),
            });
        }

        params.push(END);
        let mut context = null_mut();
        check(unsafe {
            sys::mpv_render_context_create(&mut context, mpv.ctx.as_ptr(), params.as_mut_ptr())
        })?;

        let callback: Box<Callback> = Box::new(Box::new(callback));
        unsafe {
            sys::mpv_render_context_set_update_callback(
                context,
                Some(on_update),
                (&raw const *callback) as *mut c_void,
            );
        }
        Ok(Self {
            context,
            _callback: callback,
            #[cfg(target_os = "linux")]
            _gpu: gpu,
        })
    }

    /// Checks if there is a new frame to draw.
    pub fn has_new_frame(&self) -> bool {
        let flags = unsafe { sys::mpv_render_context_update(self.context) };
        flags & u64::from(sys::mpv_render_update_flag_MPV_RENDER_UPDATE_FRAME) != 0
    }

    pub fn render(&self, fbo: i32, (w, h): (i32, i32)) -> Result<(), String> {
        let mut fbo = sys::mpv_opengl_fbo {
            fbo,
            w,
            h,
            internal_format: 0,
        };
        let mut flip: c_int = 1;
        let mut params = [
            sys::mpv_render_param {
                type_: sys::mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_FBO,
                data: (&raw mut fbo).cast(),
            },
            sys::mpv_render_param {
                type_: sys::mpv_render_param_type_MPV_RENDER_PARAM_FLIP_Y,
                data: (&raw mut flip).cast(),
            },
            END,
        ];
        check(unsafe { sys::mpv_render_context_render(self.context, params.as_mut_ptr()) })
    }
}

impl Drop for RenderContext {
    fn drop(&mut self) {
        // The callback is freed after everything on the mpv side is gone.
        unsafe { sys::mpv_render_context_free(self.context) };
    }
}

const END: sys::mpv_render_param = sys::mpv_render_param {
    type_: sys::mpv_render_param_type_MPV_RENDER_PARAM_INVALID,
    data: null_mut(),
};

fn check(code: c_int) -> Result<(), String> {
    if code >= 0 {
        return Ok(());
    }
    let text = unsafe { CStr::from_ptr(sys::mpv_error_string(code)) };
    Err(text.to_string_lossy().into_owned())
}

unsafe extern "C" fn get_proc_address(loader: *mut c_void, name: *const c_char) -> *mut c_void {
    let loader = unsafe { *(loader as *const &Loader) };
    loader(unsafe { CStr::from_ptr(name) }) as *mut c_void
}

unsafe extern "C" fn on_update(callback: *mut c_void) {
    let callback = unsafe { &*(callback as *const Callback) };
    callback();
}

/// Device file of the GPU that draws the screen.
///
/// mpv needs this device to draw decoded frames on AMD and Intel without copying them through
/// memory.
#[cfg(target_os = "linux")]
mod gpu {
    use std::fs::File;
    use std::os::unix::ffi::OsStrExt;

    use super::*;

    const EGL_VENDOR: i32 = 0x3053;
    const EGL_DEVICE_EXT: i32 = 0x322C;
    const EGL_DRM_RENDER_NODE_FILE_EXT: i32 = 0x3377;

    type GetCurrentDisplay = unsafe extern "C" fn() -> *mut c_void;
    type QueryString = unsafe extern "C" fn(*mut c_void, i32) -> *const c_char;
    type QueryDisplayAttrib = unsafe extern "C" fn(*mut c_void, i32, *mut isize) -> u32;
    type QueryDeviceString = unsafe extern "C" fn(*mut c_void, i32) -> *const c_char;

    /// `None` on NVIDIA. mpv uses NVDEC there and does not need it, and checking VA-API as well
    /// would make the start slower.
    pub fn open(loader: &Loader) -> Option<File> {
        let find = |name: &CStr| Some(loader(name)).filter(|address| !address.is_null());
        let path = unsafe {
            let current_display = std::mem::transmute::<*const c_void, GetCurrentDisplay>(find(
                c"eglGetCurrentDisplay",
            )?);
            let query_string =
                std::mem::transmute::<*const c_void, QueryString>(find(c"eglQueryString")?);
            let query_display = std::mem::transmute::<*const c_void, QueryDisplayAttrib>(find(
                c"eglQueryDisplayAttribEXT",
            )?);
            let query_device = std::mem::transmute::<*const c_void, QueryDeviceString>(find(
                c"eglQueryDeviceStringEXT",
            )?);

            let display = current_display();
            if display.is_null() {
                return None;
            }
            let vendor = query_string(display, EGL_VENDOR);
            if !vendor.is_null() && CStr::from_ptr(vendor) == c"NVIDIA" {
                return None;
            }
            let mut device = 0;
            if query_display(display, EGL_DEVICE_EXT, &mut device) == 0 {
                return None;
            }
            let path = query_device(device as *mut c_void, EGL_DRM_RENDER_NODE_FILE_EXT);
            if path.is_null() {
                return None;
            }
            CStr::from_ptr(path)
        };
        let path = std::ffi::OsStr::from_bytes(path.to_bytes());
        File::options().read(true).write(true).open(path).ok()
    }
}
