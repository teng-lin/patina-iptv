//! ANGLE (OpenGL ES on D3D11) + shared `ID3D11Texture2D` bridge for Windows.
//!
//! Dynamically loads `libEGL.dll` and `libGLESv2.dll` (next to the executable
//! first, then standard search path). Each player owns an ANGLE EGL context on
//! D3D11 and renders libmpv frames into a `D3D11_RESOURCE_MISC_SHARED` BGRA
//! texture bound via `EGL_D3D_TEXTURE_2D_SHARE_HANDLE_ANGLE`. Direct2D opens
//! that shared handle on NSH's `ID3D11Device` and wraps it as an `ID2D1Bitmap1`
//! with `CreateBitmapFromDxgiSurface` — zero CPU pixel conversion, zero CPU
//! scaling, and zero RAM→VRAM frame copies.
use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
use std::path::PathBuf;
use std::sync::OnceLock;

use nsh_platform_windows::windows;
use windows::Win32::{
    Foundation::{HANDLE, HMODULE},
    Graphics::{
        Direct2D::{
            Common::{D2D1_ALPHA_MODE_IGNORE, D2D1_PIXEL_FORMAT},
            D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_PROPERTIES1, ID2D1Bitmap1, ID2D1DeviceContext,
        },
        Direct3D11::{
            D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_RESOURCE_MISC_SHARED,
            D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, ID3D11Device, ID3D11Texture2D,
        },
        Dxgi::{
            Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
            IDXGIResource, IDXGISurface,
        },
    },
    System::LibraryLoader::{GetModuleFileNameW, GetProcAddress, LoadLibraryW},
};
use windows::core::{Interface, PCSTR, PCWSTR};

type EglDisplay = *mut c_void;
type EglConfig = *mut c_void;
type EglContext = *mut c_void;
type EglSurface = *mut c_void;
type EglNativeDisplay = *mut c_void;
type EglAttrib = isize;
type EglBoolean = c_uint;
type EglInt = c_int;
type EglEnum = c_uint;

const EGL_FALSE: EglBoolean = 0;
const EGL_NONE: EglInt = 0x3038;
const EGL_ALPHA_SIZE: EglInt = 0x3021;
const EGL_BLUE_SIZE: EglInt = 0x3022;
const EGL_GREEN_SIZE: EglInt = 0x3023;
const EGL_RED_SIZE: EglInt = 0x3024;
const EGL_SURFACE_TYPE: EglInt = 0x3033;
const EGL_PBUFFER_BIT: EglInt = 0x0001;
const EGL_RENDERABLE_TYPE: EglInt = 0x3040;
const EGL_OPENGL_ES2_BIT: EglInt = 0x0004;
const EGL_OPENGL_ES3_BIT: EglInt = 0x0040;
const EGL_WIDTH: EglInt = 0x3057;
const EGL_HEIGHT: EglInt = 0x3056;
const EGL_TEXTURE_RGBA: EglInt = 0x305E;
const EGL_TEXTURE_2D: EglInt = 0x305F;
const EGL_TEXTURE_FORMAT: EglInt = 0x3080;
const EGL_TEXTURE_TARGET: EglInt = 0x3081;
const EGL_CONTEXT_CLIENT_VERSION: EglInt = 0x3098;

const EGL_D3D_TEXTURE_2D_SHARE_HANDLE_ANGLE: EglEnum = 0x3200;
const EGL_PLATFORM_ANGLE_ANGLE: EglEnum = 0x3202;
const EGL_PLATFORM_ANGLE_TYPE_ANGLE: EglInt = 0x3203;
const EGL_PLATFORM_ANGLE_TYPE_D3D11_ANGLE: EglInt = 0x3208;
const EGL_DEVICE_EXT: EglInt = 0x322C;
const EGL_D3D11_DEVICE_ANGLE: EglInt = 0x33A1;

type FnEglGetProcAddress = unsafe extern "system" fn(*const c_char) -> *mut c_void;
type FnEglGetPlatformDisplayExt =
    unsafe extern "system" fn(EglEnum, EglNativeDisplay, *const EglInt) -> EglDisplay;
type FnEglInitialize = unsafe extern "system" fn(EglDisplay, *mut EglInt, *mut EglInt) -> EglBoolean;
type FnEglTerminate = unsafe extern "system" fn(EglDisplay) -> EglBoolean;
type FnEglChooseConfig = unsafe extern "system" fn(
    EglDisplay,
    *const EglInt,
    *mut EglConfig,
    EglInt,
    *mut EglInt,
) -> EglBoolean;
type FnEglCreateContext =
    unsafe extern "system" fn(EglDisplay, EglConfig, EglContext, *const EglInt) -> EglContext;
type FnEglDestroyContext = unsafe extern "system" fn(EglDisplay, EglContext) -> EglBoolean;
type FnEglCreatePbufferSurface =
    unsafe extern "system" fn(EglDisplay, EglConfig, *const EglInt) -> EglSurface;
type FnEglCreatePbufferFromClientBuffer = unsafe extern "system" fn(
    EglDisplay,
    EglEnum,
    *mut c_void,
    EglConfig,
    *const EglInt,
) -> EglSurface;
type FnEglDestroySurface = unsafe extern "system" fn(EglDisplay, EglSurface) -> EglBoolean;
type FnEglMakeCurrent =
    unsafe extern "system" fn(EglDisplay, EglSurface, EglSurface, EglContext) -> EglBoolean;
type FnEglGetError = unsafe extern "system" fn() -> EglInt;
type FnEglQueryDisplayAttribExt =
    unsafe extern "system" fn(EglDisplay, EglInt, *mut EglAttrib) -> EglBoolean;
type FnEglQueryDeviceAttribExt =
    unsafe extern "system" fn(*mut c_void, EglInt, *mut EglAttrib) -> EglBoolean;
type FnGlFinish = unsafe extern "system" fn();

struct AngleLib {
    egl_mod: HMODULE,
    gles_mod: HMODULE,
    get_proc_address: FnEglGetProcAddress,
    get_platform_display_ext: FnEglGetPlatformDisplayExt,
    initialize: FnEglInitialize,
    terminate: FnEglTerminate,
    choose_config: FnEglChooseConfig,
    create_context: FnEglCreateContext,
    destroy_context: FnEglDestroyContext,
    create_pbuffer_surface: FnEglCreatePbufferSurface,
    create_pbuffer_from_client_buffer: FnEglCreatePbufferFromClientBuffer,
    destroy_surface: FnEglDestroySurface,
    make_current: FnEglMakeCurrent,
    get_error: FnEglGetError,
    query_display_attrib_ext: FnEglQueryDisplayAttribExt,
    query_device_attrib_ext: FnEglQueryDeviceAttribExt,
    gl_finish: FnGlFinish,
}

// SAFETY: loaded DLL handles and function pointers live for the process lifetime.
unsafe impl Send for AngleLib {}
unsafe impl Sync for AngleLib {}

static ANGLE_LIB: OnceLock<Option<AngleLib>> = OnceLock::new();

fn load_dll(name: &str) -> Option<HMODULE> {
    let mut exe_buf = vec![0u16; 1024];
    let len = unsafe { GetModuleFileNameW(None, &mut exe_buf) } as usize;
    if len > 0 && len < exe_buf.len() {
        let exe = PathBuf::from(String::from_utf16_lossy(&exe_buf[..len]));
        if let Some(dir) = exe.parent() {
            let candidate = dir.join(name);
            if candidate.is_file() {
                let mut wide: Vec<u16> = candidate.to_string_lossy().encode_utf16().collect();
                wide.push(0);
                if let Ok(m) = unsafe { LoadLibraryW(PCWSTR(wide.as_ptr())) } {
                    return Some(m);
                }
            }
        }
    }
    let mut wide: Vec<u16> = name.encode_utf16().collect();
    wide.push(0);
    unsafe { LoadLibraryW(PCWSTR(wide.as_ptr())) }.ok()
}

unsafe fn dll_sym<T>(module: HMODULE, name: &CStr) -> Option<T> {
    let ptr = unsafe { GetProcAddress(module, PCSTR(name.as_ptr().cast())) }?;
    Some(unsafe { std::mem::transmute_copy::<_, T>(&ptr) })
}

unsafe fn egl_ext<T>(get_proc: FnEglGetProcAddress, name: &CStr) -> Option<T> {
    let ptr = unsafe { get_proc(name.as_ptr()) };
    if ptr.is_null() {
        return None;
    }
    Some(unsafe { std::mem::transmute_copy::<_, T>(&ptr) })
}

fn lib() -> Option<&'static AngleLib> {
    ANGLE_LIB
        .get_or_init(|| {
            let egl_mod = load_dll("libEGL.dll")?;
            let gles_mod = load_dll("libGLESv2.dll")?;
            unsafe {
                let get_proc_address: FnEglGetProcAddress =
                    dll_sym(egl_mod, c"eglGetProcAddress")?;
                let get_platform_display_ext: FnEglGetPlatformDisplayExt =
                    egl_ext(get_proc_address, c"eglGetPlatformDisplayEXT")?;
                let query_display_attrib_ext: FnEglQueryDisplayAttribExt =
                    egl_ext(get_proc_address, c"eglQueryDisplayAttribEXT")?;
                let query_device_attrib_ext: FnEglQueryDeviceAttribExt =
                    egl_ext(get_proc_address, c"eglQueryDeviceAttribEXT")?;
                Some(AngleLib {
                    egl_mod,
                    gles_mod,
                    get_proc_address,
                    get_platform_display_ext,
                    initialize: dll_sym(egl_mod, c"eglInitialize")?,
                    terminate: dll_sym(egl_mod, c"eglTerminate")?,
                    choose_config: dll_sym(egl_mod, c"eglChooseConfig")?,
                    create_context: dll_sym(egl_mod, c"eglCreateContext")?,
                    destroy_context: dll_sym(egl_mod, c"eglDestroyContext")?,
                    create_pbuffer_surface: dll_sym(egl_mod, c"eglCreatePbufferSurface")?,
                    create_pbuffer_from_client_buffer: dll_sym(
                        egl_mod,
                        c"eglCreatePbufferFromClientBuffer",
                    )?,
                    destroy_surface: dll_sym(egl_mod, c"eglDestroySurface")?,
                    make_current: dll_sym(egl_mod, c"eglMakeCurrent")?,
                    get_error: dll_sym(egl_mod, c"eglGetError")?,
                    query_display_attrib_ext,
                    query_device_attrib_ext,
                    gl_finish: dll_sym(gles_mod, c"glFinish")?,
                })
            }
        })
        .as_ref()
}

/// `mpv_opengl_init_params::get_proc_address` callback backed by ANGLE.
pub unsafe extern "C" fn get_proc_address(_ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    if name.is_null() {
        return std::ptr::null_mut();
    }
    let Some(a) = lib() else {
        return std::ptr::null_mut();
    };
    let p = unsafe { (a.get_proc_address)(name) };
    if !p.is_null() {
        return p;
    }
    if let Some(f) = unsafe { GetProcAddress(a.gles_mod, PCSTR(name.cast())) } {
        return f as *mut c_void;
    }
    if let Some(f) = unsafe { GetProcAddress(a.egl_mod, PCSTR(name.cast())) } {
        return f as *mut c_void;
    }
    std::ptr::null_mut()
}

struct SharedTarget {
    _texture: ID3D11Texture2D,
    share_handle: HANDLE,
    surface: EglSurface,
    generation: u64,
}

struct SwapTargets {
    width: i32,
    height: i32,
    slots: [SharedTarget; 2],
    front: usize,
    has_frame: bool,
}

struct SharedDisplay {
    lib: &'static AngleLib,
    display: EglDisplay,
    config: EglConfig,
    gles_version: EglInt,
    d3d11_device: ID3D11Device,
}

// SAFETY: EGLDisplay, EGLConfig, and ID3D11Device are thread-safe process-wide handles.
unsafe impl Send for SharedDisplay {}
unsafe impl Sync for SharedDisplay {}

static SHARED_DISPLAY: OnceLock<Option<SharedDisplay>> = OnceLock::new();

fn shared_display() -> Option<&'static SharedDisplay> {
    SHARED_DISPLAY
        .get_or_init(|| {
            let a = lib()?;
            let display_attribs = [
                EGL_PLATFORM_ANGLE_TYPE_ANGLE,
                EGL_PLATFORM_ANGLE_TYPE_D3D11_ANGLE,
                EGL_NONE,
            ];
            let display = unsafe {
                (a.get_platform_display_ext)(
                    EGL_PLATFORM_ANGLE_ANGLE,
                    std::ptr::null_mut(),
                    display_attribs.as_ptr(),
                )
            };
            if display.is_null() {
                log::warn!("iptv mpv angle: eglGetPlatformDisplayEXT failed");
                return None;
            }
            let (mut major, mut minor) = (0, 0);
            if unsafe { (a.initialize)(display, &mut major, &mut minor) } == EGL_FALSE {
                log::warn!(
                    "iptv mpv angle: eglInitialize failed (0x{:x})",
                    unsafe { (a.get_error)() }
                );
                return None;
            }

            let mut egl_device: EglAttrib = 0;
            if unsafe { (a.query_display_attrib_ext)(display, EGL_DEVICE_EXT, &mut egl_device) }
                == EGL_FALSE
                || egl_device == 0
            {
                log::warn!("iptv mpv angle: EGL_DEVICE_EXT unavailable");
                unsafe { (a.terminate)(display) };
                return None;
            }
            let mut d3d_ptr: EglAttrib = 0;
            if unsafe {
                (a.query_device_attrib_ext)(
                    egl_device as *mut c_void,
                    EGL_D3D11_DEVICE_ANGLE,
                    &mut d3d_ptr,
                )
            } == EGL_FALSE
                || d3d_ptr == 0
            {
                log::warn!("iptv mpv angle: EGL_D3D11_DEVICE_ANGLE unavailable");
                unsafe { (a.terminate)(display) };
                return None;
            }
            let d3d11_device = unsafe {
                ID3D11Device::from_raw_borrowed(&(d3d_ptr as *mut c_void)).cloned()?
            };

            let (config, gles_version) = choose_config(a, display).or_else(|| {
                unsafe { (a.terminate)(display) };
                None
            })?;

            log::info!(
                "iptv mpv angle: initialized shared EGL {major}.{minor} (GLES {gles_version}, D3D11)"
            );
            Some(SharedDisplay {
                lib: a,
                display,
                config,
                gles_version,
                d3d11_device,
            })
        })
        .as_ref()
}

/// One player's ANGLE D3D11 context and double-buffered shared render targets.
pub struct AngleContext {
    lib: &'static AngleLib,
    display: EglDisplay,
    config: EglConfig,
    context: EglContext,
    dummy_surface: EglSurface,
    d3d11_device: ID3D11Device,
    targets: Option<SwapTargets>,
    next_gen: u64,
    /// Per-(host-D3D11-dc, slot-generation) cached Direct2D bitmaps.
    d2d_cache: HashMap<(usize, u64), ID2D1Bitmap1>,
}

impl AngleContext {
    pub fn new() -> Option<Self> {
        let shared = shared_display()?;
        let a = shared.lib;
        let display = shared.display;
        let config = shared.config;

        let ctx_attribs = [EGL_CONTEXT_CLIENT_VERSION, shared.gles_version, EGL_NONE];
        let context = unsafe {
            (a.create_context)(display, config, std::ptr::null_mut(), ctx_attribs.as_ptr())
        };
        if context.is_null() {
            log::warn!(
                "iptv mpv angle: eglCreateContext failed (0x{:x})",
                unsafe { (a.get_error)() }
            );
            return None;
        }

        let dummy_attribs = [EGL_WIDTH, 1, EGL_HEIGHT, 1, EGL_NONE];
        let dummy_surface =
            unsafe { (a.create_pbuffer_surface)(display, config, dummy_attribs.as_ptr()) };
        if dummy_surface.is_null() {
            log::warn!(
                "iptv mpv angle: dummy pbuffer failed (0x{:x})",
                unsafe { (a.get_error)() }
            );
            unsafe {
                (a.destroy_context)(display, context);
            }
            return None;
        }

        if unsafe { (a.make_current)(display, dummy_surface, dummy_surface, context) } == EGL_FALSE
        {
            log::warn!(
                "iptv mpv angle: eglMakeCurrent failed (0x{:x})",
                unsafe { (a.get_error)() }
            );
            unsafe {
                (a.destroy_surface)(display, dummy_surface);
                (a.destroy_context)(display, context);
            }
            return None;
        }

        Some(Self {
            lib: a,
            display,
            config,
            context,
            dummy_surface,
            d3d11_device: shared.d3d11_device.clone(),
            targets: None,
            next_gen: 1,
            d2d_cache: HashMap::new(),
        })
    }

    pub fn make_current(&self) -> bool {
        unsafe {
            (self.lib.make_current)(
                self.display,
                self.dummy_surface,
                self.dummy_surface,
                self.context,
            ) != EGL_FALSE
        }
    }

    pub fn target_size(&self) -> Option<(i32, i32)> {
        let t = self.targets.as_ref()?;
        t.has_frame.then_some((t.width, t.height))
    }

    fn create_slot(&mut self, width: i32, height: i32) -> Option<SharedTarget> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width as u32,
            Height: height as u32,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: D3D11_RESOURCE_MISC_SHARED.0 as u32,
        };
        let mut texture: Option<ID3D11Texture2D> = None;
        if unsafe { self.d3d11_device.CreateTexture2D(&desc, None, Some(&mut texture)) }.is_err() {
            log::warn!("iptv mpv angle: CreateTexture2D({width}x{height}) failed");
            return None;
        }
        let texture = texture?;
        let resource: IDXGIResource = texture.cast().ok()?;
        let Ok(share_handle) = (unsafe { resource.GetSharedHandle() }) else {
            log::warn!("iptv mpv angle: GetSharedHandle failed");
            return None;
        };
        let surface_attribs = [
            EGL_WIDTH,
            width,
            EGL_HEIGHT,
            height,
            EGL_TEXTURE_TARGET,
            EGL_TEXTURE_2D,
            EGL_TEXTURE_FORMAT,
            EGL_TEXTURE_RGBA,
            EGL_NONE,
        ];
        let surface = unsafe {
            (self.lib.create_pbuffer_from_client_buffer)(
                self.display,
                EGL_D3D_TEXTURE_2D_SHARE_HANDLE_ANGLE,
                share_handle.0,
                self.config,
                surface_attribs.as_ptr(),
            )
        };
        if surface.is_null() {
            log::warn!(
                "iptv mpv angle: eglCreatePbufferFromClientBuffer failed (0x{:x})",
                unsafe { (self.lib.get_error)() }
            );
            return None;
        }
        let generation = self.next_gen;
        self.next_gen = self.next_gen.wrapping_add(1);
        Some(SharedTarget {
            _texture: texture,
            share_handle,
            surface,
            generation,
        })
    }

    fn destroy_targets(&mut self) {
        self.make_current();
        if let Some(old) = self.targets.take() {
            for slot in old.slots {
                unsafe { (self.lib.destroy_surface)(self.display, slot.surface) };
            }
        }
        self.d2d_cache.clear();
    }

    /// Ensures double-buffered shared `ID3D11Texture2D` targets exist at
    /// `width`×`height` and makes the **back** buffer current as FBO 0.
    pub fn begin_frame(&mut self, width: i32, height: i32) -> bool {
        if width <= 0 || height <= 0 {
            return false;
        }
        let matches = self
            .targets
            .as_ref()
            .is_some_and(|t| t.width == width && t.height == height);
        if !matches {
            self.destroy_targets();
            let Some(s0) = self.create_slot(width, height) else {
                return false;
            };
            let Some(s1) = self.create_slot(width, height) else {
                unsafe { (self.lib.destroy_surface)(self.display, s0.surface) };
                return false;
            };
            self.targets = Some(SwapTargets {
                width,
                height,
                slots: [s0, s1],
                front: 0,
                has_frame: false,
            });
        }
        let Some(targets) = self.targets.as_ref() else {
            return false;
        };
        let back = 1 - targets.front;
        let surf = targets.slots[back].surface;
        unsafe { (self.lib.make_current)(self.display, surf, surf, self.context) != EGL_FALSE }
    }

    /// Completes GPU rendering into the back buffer and flips it to front so
    /// Direct2D on NSH's D3D11 device always reads a fully rendered frame.
    pub fn finish_and_flip(&mut self) {
        unsafe { (self.lib.gl_finish)() };
        if let Some(targets) = self.targets.as_mut() {
            targets.front = 1 - targets.front;
            targets.has_frame = true;
        }
    }

    /// Returns a Direct2D bitmap wrapping the current **front** shared
    /// `ID3D11Texture2D` on `dc`'s underlying D3D11 device.
    pub fn d2d_bitmap(&mut self, dc: &ID2D1DeviceContext) -> Option<ID2D1Bitmap1> {
        let targets = self.targets.as_ref()?;
        if !targets.has_frame {
            return None;
        }
        let front = &targets.slots[targets.front];
        let cache_key = (dc.as_raw() as usize, front.generation);
        if let Some(bmp) = self.d2d_cache.get(&cache_key) {
            return Some(bmp.clone());
        }

        // Obtain NSH's D3D11 device from the Direct2D context's current DXGI target.
        let d2d_target = unsafe { dc.GetTarget() }.ok()?;
        let target_bmp: ID2D1Bitmap1 = d2d_target.cast().ok()?;
        let target_surf: IDXGISurface = unsafe { target_bmp.GetSurface() }.ok()?;
        let host_d3d: ID3D11Device = unsafe { target_surf.GetDevice() }.ok()?;

        let mut opened: Option<ID3D11Texture2D> = None;
        unsafe { host_d3d.OpenSharedResource(front.share_handle, &mut opened) }.ok()?;
        let shared_tex = opened?;
        let shared_surf: IDXGISurface = shared_tex.cast().ok()?;
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            ..Default::default()
        };
        let bmp = unsafe { dc.CreateBitmapFromDxgiSurface(&shared_surf, Some(&props)) }.ok()?;
        self.d2d_cache.insert(cache_key, bmp.clone());
        Some(bmp)
    }
}

impl Drop for AngleContext {
    fn drop(&mut self) {
        self.destroy_targets();
        unsafe {
            (self.lib.make_current)(
                self.display,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            (self.lib.destroy_surface)(self.display, self.dummy_surface);
            (self.lib.destroy_context)(self.display, self.context);
        }
    }
}

fn choose_config(a: &AngleLib, display: EglDisplay) -> Option<(EglConfig, EglInt)> {
    for (bit, version) in [(EGL_OPENGL_ES3_BIT, 3), (EGL_OPENGL_ES2_BIT, 2)] {
        let attribs = [
            EGL_RED_SIZE,
            8,
            EGL_GREEN_SIZE,
            8,
            EGL_BLUE_SIZE,
            8,
            EGL_ALPHA_SIZE,
            8,
            EGL_RENDERABLE_TYPE,
            bit,
            EGL_SURFACE_TYPE,
            EGL_PBUFFER_BIT,
            EGL_NONE,
        ];
        let mut config: EglConfig = std::ptr::null_mut();
        let mut count: EglInt = 0;
        if unsafe { (a.choose_config)(display, attribs.as_ptr(), &mut config, 1, &mut count) }
            != EGL_FALSE
            && count > 0
            && !config.is_null()
        {
            return Some((config, version));
        }
    }
    log::warn!("iptv mpv angle: no matching EGLConfig found");
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_USAGE_STAGING,
    };

    fn read_front_pixel_bgra(ctx: &AngleContext) -> [u8; 4] {
        let targets = ctx.targets.as_ref().expect("targets present");
        let front = &targets.slots[targets.front];
        let desc = D3D11_TEXTURE2D_DESC {
            Width: targets.width as u32,
            Height: targets.height as u32,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut staging: Option<ID3D11Texture2D> = None;
        unsafe {
            ctx.d3d11_device
                .CreateTexture2D(&desc, None, Some(&mut staging))
                .expect("staging texture");
            let staging = staging.unwrap();
            let imm = ctx.d3d11_device.GetImmediateContext().expect("imm ctx");
            imm.CopyResource(&staging, &front._texture);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            imm.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .expect("map staging");
            let px = std::slice::from_raw_parts(mapped.pData.cast::<u8>(), 4);
            let out = [px[0], px[1], px[2], px[3]];
            imm.Unmap(&staging, 0);
            out
        }
    }

    fn clear_current(ctx: &AngleContext, r: f32, g: f32, b: f32, a: f32) {
        unsafe {
            let clear_color: unsafe extern "system" fn(f32, f32, f32, f32) =
                dll_sym(ctx.lib.gles_mod, c"glClearColor").expect("glClearColor");
            let clear: unsafe extern "system" fn(u32) =
                dll_sym(ctx.lib.gles_mod, c"glClear").expect("glClear");
            clear_color(r, g, b, a);
            clear(0x4000);
        }
    }

    #[test]
    fn multiview_drop_preserves_first_player_and_color_order() {
        let Some(mut p1) = AngleContext::new() else {
            // Headless / no libEGL.dll on PATH: skip GPU test cleanly.
            return;
        };
        let mut p2 = AngleContext::new().expect("second multiview ANGLE context");

        assert!(p1.begin_frame(320, 180));
        clear_current(&p1, 1.0, 0.25, 0.0, 1.0);
        p1.finish_and_flip();

        assert!(p2.begin_frame(160, 90));
        clear_current(&p2, 0.0, 0.0, 1.0, 1.0);
        p2.finish_and_flip();

        // Exit multiview: drop second player; shared EGLDisplay must remain live.
        drop(p2);

        // Player 1 resizes (e.g. PiP -> fullscreen) and renders a fresh frame.
        assert!(p1.begin_frame(640, 360));
        clear_current(&p1, 1.0, 0.0, 0.0, 1.0);
        p1.finish_and_flip();
        assert_eq!(p1.target_size(), Some((640, 360)));

        // Verify exact BGRA byte order on DXGI_FORMAT_B8G8R8A8_UNORM for pure red (1,0,0,1).
        let bgra = read_front_pixel_bgra(&p1);
        assert_eq!(bgra, [0, 0, 255, 255], "expected pure red as BGRA [0,0,255,255], got {bgra:?}");
    }
}
