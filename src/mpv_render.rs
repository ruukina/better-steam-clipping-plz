//! mpv가 영상을 그리는 OpenGL 화면.
//!
//! `libmpv2`의 `RenderContext`로는 화면이 쓰는 GPU를 mpv에 알려줄 수 없어서 libmpv를 직접 부른다.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr::null_mut;

use libmpv2::Mpv;
use libmpv2_sys as sys;

/// OpenGL 함수의 주소를 찾는 함수.
pub type Loader = dyn Fn(&CStr) -> *const c_void + Send + Sync;

type Callback = Box<dyn Fn() + Send>;

pub struct RenderContext {
    context: *mut sys::mpv_render_context,
    // mpv가 주소로 부르므로 위치가 바뀌지 않게 한 번 더 감싼다.
    _callback: Box<Callback>,
    #[cfg(target_os = "linux")]
    _gpu: Option<std::fs::File>,
}

impl RenderContext {
    /// 지금 켜져 있는 OpenGL 화면에 연결한다. mpv가 새 프레임을 준비하면 `callback`을 부른다.
    ///
    /// 이후의 모든 함수도 같은 OpenGL 화면이 켜진 채로 불러야 한다.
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

    /// 그릴 새 프레임이 있는지 확인한다.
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
        // 콜백은 mpv 쪽이 모두 정리된 뒤에 해제된다.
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

/// 화면을 그리는 GPU의 장치 파일.
///
/// AMD와 Intel에서 디코딩한 장면을 메모리로 복사하지 않고 그리려면 mpv가 이 장치를 알아야 한다.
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

    /// NVIDIA에서는 `None`이다. mpv가 NVDEC을 쓰므로 필요 없고, 넘기면 VA-API까지 확인하느라
    /// 시작이 늦어진다.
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
