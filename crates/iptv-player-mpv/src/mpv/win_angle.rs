//! ANGLE (OpenGL ES on D3D11) + shared `ID3D11Texture2D` bridge for Windows.
//!
//! Dynamically loads `libEGL.dll` and `libGLESv2.dll` from the application
//! directory (falling back to system search flags only). A single process-wide
//! ANGLE D3D11 `EGLDisplay` is shared across players (recreated if the D3D11
//! device is removed). Each player owns its own `EGLContext` and double-buffered
//! `D3D11_RESOURCE_MISC_SHARED` BGRA textures bound via
//! `EGL_D3D_TEXTURE_2D_SHARE_HANDLE_ANGLE`. Direct2D opens the front shared
//! handle on NSH's `ID3D11Device` and wraps it as an `ID2D1Bitmap1` via
//! `CreateBitmapFromDxgiSurface` — zero CPU pixel conversion, zero CPU scaling,
//! and zero RAM→VRAM frame copies. GPU fences order the two devices where the
//! system has them ([`super::win_fence`]); elsewhere the UI thread waits.
use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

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
    System::LibraryLoader::{
        GetModuleFileNameW, GetProcAddress, LOAD_LIBRARY_SEARCH_APPLICATION_DIR,
        LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW, LoadLibraryW,
    },
};
use windows::core::{Interface, PCSTR, PCWSTR};

use super::win_fence::Fences;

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
const EGL_CONTEXT_LOST: EglInt = 0x300E;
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
type FnEglInitialize =
    unsafe extern "system" fn(EglDisplay, *mut EglInt, *mut EglInt) -> EglBoolean;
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
type FnGlVoid = unsafe extern "system" fn();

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
    gl_finish: FnGlVoid,
    gl_flush: FnGlVoid,
}

// SAFETY: loaded DLL handles and resolved function pointers remain valid and
// immutable for the process lifetime.
unsafe impl Send for AngleLib {}
// SAFETY: all resolved EGL/GLES entry points are immutable function pointers.
unsafe impl Sync for AngleLib {}

static ANGLE_LIB: OnceLock<Option<AngleLib>> = OnceLock::new();

fn load_path(path: &std::path::Path) -> Option<HMODULE> {
    if !path.is_file() {
        return None;
    }
    let mut wide: Vec<u16> = path.to_string_lossy().encode_utf16().collect();
    wide.push(0);
    // SAFETY: `wide` is NUL-terminated UTF-16 pointing to an existing file.
    unsafe { LoadLibraryW(PCWSTR(wide.as_ptr())) }.ok()
}

fn load_dll(name: &str) -> Option<HMODULE> {
    let mut exe_buf = vec![0u16; 1024];
    // SAFETY: `exe_buf` is writable for `exe_buf.len()` u16 elements.
    let len = unsafe { GetModuleFileNameW(None, &mut exe_buf) } as usize;
    if len > 0 && len < exe_buf.len() {
        let exe = PathBuf::from(String::from_utf16_lossy(&exe_buf[..len]));
        if let Some(dir) = exe.parent() {
            if let Some(m) = load_path(&dir.join(name)) {
                return Some(m);
            }
            // Test executables live in `target/<profile>/deps/`, while staged
            // runtime DLLs live in `target/<profile>/`.
            #[cfg(test)]
            if let Some(parent) = dir.parent()
                && let Some(m) = load_path(&parent.join(name))
            {
                return Some(m);
            }
        }
    }
    let mut wide: Vec<u16> = name.encode_utf16().collect();
    wide.push(0);
    // Restrict fallback lookup to the app directory and System32 so arbitrary
    // `PATH` entries cannot hijack ANGLE.
    // SAFETY: `wide` is NUL-terminated UTF-16 and flags are valid Win32 search flags.
    unsafe {
        LoadLibraryExW(
            PCWSTR(wide.as_ptr()),
            None,
            LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    }
    .ok()
}

/// Resolves an exported symbol from `module` and casts it to function pointer `T`.
///
/// # Safety
/// `T` must match the exact ABI and signature of the exported symbol `name`.
unsafe fn dll_sym<T>(module: HMODULE, name: &CStr) -> Option<T> {
    // SAFETY: `module` is a live HMODULE and `name` is NUL-terminated ASCII.
    let ptr = unsafe { GetProcAddress(module, PCSTR(name.as_ptr().cast())) }?;
    // SAFETY: caller guarantees `T` is a function pointer matching `name`.
    Some(unsafe { std::mem::transmute_copy::<_, T>(&ptr) })
}

/// Resolves an EGL extension function via `eglGetProcAddress`.
///
/// # Safety
/// `T` must match the exact ABI and signature of the EGL extension `name`.
unsafe fn egl_ext<T>(get_proc: FnEglGetProcAddress, name: &CStr) -> Option<T> {
    // SAFETY: `get_proc` is a valid `eglGetProcAddress` and `name` is NUL-terminated.
    let ptr = unsafe { get_proc(name.as_ptr()) };
    if ptr.is_null() {
        return None;
    }
    // SAFETY: caller guarantees `T` is a function pointer matching `name`.
    Some(unsafe { std::mem::transmute_copy::<_, T>(&ptr) })
}

fn lib() -> Option<&'static AngleLib> {
    ANGLE_LIB
        .get_or_init(|| {
            let egl_mod = load_dll("libEGL.dll")?;
            let gles_mod = load_dll("libGLESv2.dll")?;
            // SAFETY: each resolved symbol matches its documented EGL 1.5 / GLES 3 signature.
            unsafe {
                let get_proc_address: FnEglGetProcAddress = dll_sym(egl_mod, c"eglGetProcAddress")?;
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
                    gl_flush: dll_sym(gles_mod, c"glFlush")?,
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
    // SAFETY: mpv passes a NUL-terminated OpenGL/EGL function name.
    let p = unsafe { (a.get_proc_address)(name) };
    if !p.is_null() {
        return p;
    }
    // SAFETY: `gles_mod` and `egl_mod` are live DLL handles and `name` is NUL-terminated.
    if let Some(f) = unsafe { GetProcAddress(a.gles_mod, PCSTR(name.cast())) } {
        return f as *mut c_void;
    }
    // SAFETY: as above.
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
    /// Triple-buffered shared textures so ANGLE never overwrites a slot while
    /// NSH Direct2D's GPU queue is still sampling an earlier frame.
    slots: [SharedTarget; 3],
    front: usize,
    has_frame: bool,
}

#[derive(Clone)]
struct SharedDisplay {
    lib: &'static AngleLib,
    display: EglDisplay,
    config: EglConfig,
    gles_version: EglInt,
    d3d11_device: ID3D11Device,
}

// SAFETY: EGLDisplay, EGLConfig, and ID3D11Device are process-wide COM/EGL handles
// safe to share across threads (serialized by `SHARED_DISPLAY` mutex on init/reset).
unsafe impl Send for SharedDisplay {}
// SAFETY: as above.
unsafe impl Sync for SharedDisplay {}

struct SharedDisplayState {
    current: Option<SharedDisplay>,
    active_contexts: usize,
    retired: bool,
}

static SHARED_DISPLAY: Mutex<SharedDisplayState> = Mutex::new(SharedDisplayState {
    current: None,
    active_contexts: 0,
    retired: false,
});

fn init_shared_display() -> Option<SharedDisplay> {
    let a = lib()?;
    let display_attribs = [
        EGL_PLATFORM_ANGLE_TYPE_ANGLE,
        EGL_PLATFORM_ANGLE_TYPE_D3D11_ANGLE,
        EGL_NONE,
    ];
    // SAFETY: valid ANGLE platform enum and `EGL_NONE`-terminated attribute list.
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
    // SAFETY: `display` is a live EGLDisplay and output pointers are valid.
    if unsafe { (a.initialize)(display, &mut major, &mut minor) } == EGL_FALSE {
        // SAFETY: `eglGetError` has no preconditions.
        let err = unsafe { (a.get_error)() };
        log::warn!("iptv mpv angle: eglInitialize failed (0x{err:x})");
        return None;
    }

    let mut egl_device: EglAttrib = 0;
    // SAFETY: live initialized `display` and valid output pointer.
    let has_dev = unsafe { (a.query_display_attrib_ext)(display, EGL_DEVICE_EXT, &mut egl_device) };
    if has_dev == EGL_FALSE || egl_device == 0 {
        log::warn!("iptv mpv angle: EGL_DEVICE_EXT unavailable");
        // SAFETY: `display` was initialized above and not shared yet.
        unsafe { (a.terminate)(display) };
        return None;
    }
    let mut d3d_ptr: EglAttrib = 0;
    // SAFETY: `egl_device` is a live `EGLDeviceEXT` from `display`.
    let has_d3d = unsafe {
        (a.query_device_attrib_ext)(
            egl_device as *mut c_void,
            EGL_D3D11_DEVICE_ANGLE,
            &mut d3d_ptr,
        )
    };
    if has_d3d == EGL_FALSE || d3d_ptr == 0 {
        log::warn!("iptv mpv angle: EGL_D3D11_DEVICE_ANGLE unavailable");
        // SAFETY: `display` was initialized above and not shared yet.
        unsafe { (a.terminate)(display) };
        return None;
    }
    let raw = d3d_ptr as *mut c_void;
    // SAFETY: ANGLE returns a valid borrowed `ID3D11Device*`; `.cloned()` calls `AddRef`.
    let d3d11_device = unsafe { ID3D11Device::from_raw_borrowed(&raw) }.cloned()?;

    let (config, gles_version) = choose_config(a, display).or_else(|| {
        // SAFETY: `display` was initialized above and not shared yet.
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
}

fn acquire_shared_display() -> Option<SharedDisplay> {
    let mut state = SHARED_DISPLAY.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(existing) = state.current.as_ref() {
        // SAFETY: `GetDeviceRemovedReason` is safe to query on a live `ID3D11Device`.
        let healthy = unsafe { existing.d3d11_device.GetDeviceRemovedReason() }.is_ok();
        if healthy && !state.retired {
            let shared = existing.clone();
            state.active_contexts += 1;
            return Some(shared);
        }
        state.retired = true;
        if state.active_contexts > 0 {
            // Other players still hold contexts on this lost display; wait until
            // they release it before calling `eglTerminate` and reinitializing.
            log::warn!(
                "iptv mpv angle: D3D11 device removed; waiting for {} active player(s) to release display",
                state.active_contexts
            );
            return None;
        }
        if let Some(old) = state.current.take() {
            log::warn!("iptv mpv angle: terminating lost shared ANGLE display before reinit");
            // SAFETY: no active contexts remain on `old.display`.
            unsafe { (old.lib.terminate)(old.display) };
        }
        state.retired = false;
    }
    let created = init_shared_display()?;
    state.current = Some(created.clone());
    state.active_contexts = 1;
    state.retired = false;
    Some(created)
}

fn release_shared_display(display: EglDisplay) {
    let mut state = SHARED_DISPLAY.lock().unwrap_or_else(|e| e.into_inner());
    let matches_current = state
        .current
        .as_ref()
        .is_some_and(|cur| cur.display == display);
    if !matches_current {
        return;
    }
    state.active_contexts = state.active_contexts.saturating_sub(1);
    if state.active_contexts == 0 && state.retired {
        if let Some(old) = state.current.take() {
            log::info!("iptv mpv angle: terminating retired shared ANGLE display");
            // SAFETY: last active context on `old.display` has already been destroyed.
            unsafe { (old.lib.terminate)(old.display) };
        }
        state.retired = false;
    }
}

fn retire_shared_display(display: EglDisplay) {
    let mut state = SHARED_DISPLAY.lock().unwrap_or_else(|e| e.into_inner());
    if state
        .current
        .as_ref()
        .is_some_and(|cur| cur.display == display)
    {
        state.retired = true;
    }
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
    /// Per-(Direct2D context, host D3D11 device, slot generation) cached bitmaps.
    d2d_cache: HashMap<(usize, usize, u64), ID2D1Bitmap1>,
    /// Cached host `ID3D11Device` per Direct2D context so non-bitmap targets
    /// (such as `ID2D1CommandList` during NSH modal transitions or filter layers)
    /// reuse the known device instead of falsely falling back to software.
    host_d3d_cache: HashMap<usize, ID3D11Device>,
    gpu: Option<&'static str>,
    /// `None` where the UI thread waits for each frame instead.
    fences: Option<Fences>,
    logged_d2d_error: bool,
}

impl AngleContext {
    pub fn new() -> Option<Self> {
        let shared = acquire_shared_display()?;
        let a = shared.lib;
        let display = shared.display;
        let config = shared.config;

        let ctx_attribs = [EGL_CONTEXT_CLIENT_VERSION, shared.gles_version, EGL_NONE];
        // SAFETY: `display` and `config` are valid and `ctx_attribs` is `EGL_NONE`-terminated.
        let context = unsafe {
            (a.create_context)(display, config, std::ptr::null_mut(), ctx_attribs.as_ptr())
        };
        if context.is_null() {
            // SAFETY: `eglGetError` has no preconditions.
            let err = unsafe { (a.get_error)() };
            log::warn!("iptv mpv angle: eglCreateContext failed (0x{err:x})");
            if err == EGL_CONTEXT_LOST {
                retire_shared_display(display);
            }
            release_shared_display(display);
            return None;
        }

        let dummy_attribs = [EGL_WIDTH, 1, EGL_HEIGHT, 1, EGL_NONE];
        // SAFETY: `display` and `config` are valid and `dummy_attribs` is `EGL_NONE`-terminated.
        let dummy_surface =
            unsafe { (a.create_pbuffer_surface)(display, config, dummy_attribs.as_ptr()) };
        if dummy_surface.is_null() {
            // SAFETY: `eglGetError` has no preconditions.
            let err = unsafe { (a.get_error)() };
            log::warn!("iptv mpv angle: dummy pbuffer failed (0x{err:x})");
            // SAFETY: `context` was created on `display` and is not current.
            unsafe { (a.destroy_context)(display, context) };
            release_shared_display(display);
            return None;
        }

        // SAFETY: `display`, `dummy_surface`, and `context` are live on this thread.
        if unsafe { (a.make_current)(display, dummy_surface, dummy_surface, context) } == EGL_FALSE
        {
            // SAFETY: `eglGetError` has no preconditions.
            let err = unsafe { (a.get_error)() };
            log::warn!("iptv mpv angle: eglMakeCurrent failed (0x{err:x})");
            if err == EGL_CONTEXT_LOST {
                retire_shared_display(display);
            }
            // SAFETY: `dummy_surface` and `context` belong to `display`.
            unsafe {
                (a.destroy_surface)(display, dummy_surface);
                (a.destroy_context)(display, context);
            }
            release_shared_display(display);
            return None;
        }

        let fences = Fences::new(&shared.d3d11_device)
            .inspect_err(|err| log::info!("iptv mpv angle: no GPU fences: {err}"))
            .ok();
        Some(Self {
            lib: a,
            display,
            config,
            context,
            dummy_surface,
            d3d11_device: shared.d3d11_device,
            targets: None,
            next_gen: 1,
            d2d_cache: HashMap::new(),
            host_d3d_cache: HashMap::new(),
            gpu: None,
            fences,
            logged_d2d_error: false,
        })
    }

    pub fn make_current(&self) -> bool {
        // SAFETY: `display`, `dummy_surface`, and `context` are live for `&self`.
        let ok = unsafe {
            (self.lib.make_current)(
                self.display,
                self.dummy_surface,
                self.dummy_surface,
                self.context,
            ) != EGL_FALSE
        };
        if !ok {
            // Unbind on failure so teardown never runs against another player's context.
            // SAFETY: passing null surface/context unbinds the calling thread.
            unsafe {
                (self.lib.make_current)(
                    self.display,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                );
            }
        }
        ok
    }

    pub fn is_device_lost(&self) -> bool {
        // SAFETY: `GetDeviceRemovedReason` is safe to query on a live `ID3D11Device`.
        unsafe { self.d3d11_device.GetDeviceRemovedReason() }.is_err()
    }

    pub fn clear_d2d_cache(&mut self) {
        self.d2d_cache.clear();
        self.host_d3d_cache.clear();
    }

    pub fn target_size(&self) -> Option<(i32, i32)> {
        let t = self.targets.as_ref()?;
        t.has_frame.then_some((t.width, t.height))
    }

    pub fn front_generation(&self) -> Option<u64> {
        let t = self.targets.as_ref()?;
        t.has_frame.then_some(t.slots[t.front].generation)
    }

    pub fn is_display_retired(&self) -> bool {
        let state = SHARED_DISPLAY.lock().unwrap_or_else(|e| e.into_inner());
        state.retired
            && state
                .current
                .as_ref()
                .is_some_and(|c| c.display == self.display)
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
        // SAFETY: `d3d11_device` is live and `desc` has valid non-zero dimensions.
        if let Err(err) = unsafe {
            self.d3d11_device
                .CreateTexture2D(&desc, None, Some(&mut texture))
        } {
            log::warn!("iptv mpv angle: CreateTexture2D({width}x{height}) failed: {err}");
            return None;
        }
        let texture = texture?;
        let resource: IDXGIResource = texture.cast().ok()?;
        // SAFETY: `resource` is a live `D3D11_RESOURCE_MISC_SHARED` texture.
        let share_handle = match unsafe { resource.GetSharedHandle() } {
            Ok(h) => h,
            Err(err) => {
                log::warn!("iptv mpv angle: GetSharedHandle failed: {err}");
                return None;
            }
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
        // SAFETY: `share_handle` belongs to `texture` created on ANGLE's D3D11 device;
        // `texture` is kept alive inside `SharedTarget` for the lifetime of `surface`.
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
            // SAFETY: `eglGetError` has no preconditions.
            let err = unsafe { (self.lib.get_error)() };
            log::warn!("iptv mpv angle: eglCreatePbufferFromClientBuffer failed (0x{err:x})");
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
                // SAFETY: `slot.surface` is no longer current and belongs to `self.display`.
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
        if self.is_device_lost() {
            retire_shared_display(self.display);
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
                // SAFETY: `s0.surface` belongs to `self.display` and is not current.
                unsafe { (self.lib.destroy_surface)(self.display, s0.surface) };
                return false;
            };
            let Some(s2) = self.create_slot(width, height) else {
                // SAFETY: `s0`/`s1` surfaces belong to `self.display` and are not current.
                unsafe {
                    (self.lib.destroy_surface)(self.display, s1.surface);
                    (self.lib.destroy_surface)(self.display, s0.surface);
                }
                return false;
            };
            self.targets = Some(SwapTargets {
                width,
                height,
                slots: [s0, s1, s2],
                front: 0,
                has_frame: false,
            });
        }
        if let Some(Err(err)) = self.fences.as_mut().map(Fences::reuse_oldest)
            && !self.stop_fences("reuse", &err)
        {
            return false;
        }
        let Some(targets) = self.targets.as_ref() else {
            return false;
        };
        let back = (targets.front + 1) % targets.slots.len();
        let surf = targets.slots[back].surface;
        // SAFETY: `surf` and `self.context` are live on `self.display`.
        let ok = unsafe { (self.lib.make_current)(self.display, surf, surf, self.context) };
        if ok == EGL_FALSE {
            // SAFETY: `eglGetError` has no preconditions.
            let err = unsafe { (self.lib.get_error)() };
            log::warn!("iptv mpv angle: make_current(back) failed (0x{err:x})");
            if err == EGL_CONTEXT_LOST {
                retire_shared_display(self.display);
            }
            return false;
        }
        true
    }

    /// Submits the back buffer's frame and flips it to front. Direct2D on NSH's
    /// D3D11 device always reads a fully rendered frame: its GPU work waits for
    /// the fence, or this thread waits here. Returns whether this thread waited.
    pub fn finish_and_flip(&mut self) -> bool {
        let fenced = self.fences.as_mut().map(|fences| {
            // SAFETY: ANGLE EGL context with the back pbuffer is current on this thread.
            unsafe { (self.lib.gl_flush)() };
            fences.frame_drawn()
        });
        if let Some(Err(err)) = &fenced {
            self.drop_fences("signal", err);
        }
        let waited = !matches!(fenced, Some(Ok(())));
        if waited {
            // SAFETY: as above.
            unsafe { (self.lib.gl_finish)() };
        }
        if let Some(targets) = self.targets.as_mut() {
            targets.front = (targets.front + 1) % targets.slots.len();
            targets.has_frame = true;
        }
        waited
    }

    /// From here on, this thread waits for each frame it draws.
    fn drop_fences(&mut self, step: &str, err: &windows::core::Error) {
        log::warn!("iptv mpv angle: GPU fence {step} failed: {err}");
        self.fences = None;
    }

    /// Drops the fences and waits for the frames drawn so far. Returns false if
    /// it could not wait: those frames may be unfinished.
    #[must_use]
    fn stop_fences(&mut self, step: &str, err: &windows::core::Error) -> bool {
        self.drop_fences(step, err);
        // Another player's context may be current.
        let current = self.make_current();
        if current {
            // SAFETY: this player's context is current on this thread.
            unsafe { (self.lib.gl_finish)() };
        }
        current
    }

    /// The fixed label of the GPU ANGLE renders on ([`super::frame_timing`]).
    /// This context is current.
    pub fn gpu(&mut self) -> &'static str {
        self.gpu.get_or_insert_with(|| {
            // SAFETY: a NUL-terminated GL function name.
            let get = unsafe { get_proc_address(std::ptr::null_mut(), c"glGetString".as_ptr()) };
            super::frame_timing::current_gpu(get)
        })
    }

    /// Returns a Direct2D bitmap wrapping the current **front** shared
    /// `ID3D11Texture2D` on `dc`'s underlying D3D11 device.
    ///
    /// Returns `Ok(None)` when no frame has been rendered yet, `Ok(Some(bmp))`
    /// on success, and `Err(())` when opening/wrapping the shared texture fails
    /// (allowing the caller to fall back to software rendering).
    pub fn d2d_bitmap(&mut self, dc: &ID2D1DeviceContext) -> Result<Option<ID2D1Bitmap1>, ()> {
        if self.target_size().is_none() {
            return Ok(None);
        }

        let dc_key = dc.as_raw() as usize;
        // Obtain NSH's D3D11 device from the Direct2D context's current DXGI target.
        // When NSH draws into a non-bitmap target (e.g. `ID2D1CommandList` for modal
        // transitions or filter/blend layers), reuse the cached device for `dc` (or
        // skip this pass with `Ok(None)`) rather than permanently falling back to SW.
        let target_d3d: Option<ID3D11Device> =
            // SAFETY: `dc` is a live Direct2D device context on the UI thread.
            unsafe { dc.GetTarget() }
                .ok()
                .and_then(|t| t.cast::<ID2D1Bitmap1>().ok())
                .and_then(|bmp| {
                    // SAFETY: `bmp` is a live Direct2D target bitmap.
                    unsafe { bmp.GetSurface() }.ok()
                })
                .and_then(|surf| {
                    // SAFETY: `surf` is a live DXGI surface backed by NSH's D3D11 device.
                    unsafe { surf.GetDevice::<ID3D11Device>() }.ok()
                });
        let host_d3d = if let Some(dev) = target_d3d {
            self.host_d3d_cache.insert(dc_key, dev.clone());
            dev
        } else if let Some(cached) = self.host_d3d_cache.get(&dc_key) {
            cached.clone()
        } else {
            return Ok(None);
        };

        if let Some(Err(err)) = self.fences.as_mut().map(|fences| fences.wait_on(&host_d3d)) {
            // NSH replaces a lost device and draws again.
            // SAFETY: a live device, lost or not.
            if unsafe { host_d3d.GetDeviceRemovedReason() }.is_err() {
                self.host_d3d_cache.remove(&dc_key);
                return Ok(None);
            }
            if !self.stop_fences("wait", &err) {
                return Err(());
            }
        }
        let Some(targets) = self.targets.as_ref() else {
            return Ok(None);
        };
        let front = &targets.slots[targets.front];
        let cache_key = (dc_key, host_d3d.as_raw() as usize, front.generation);
        if let Some(bmp) = self.d2d_cache.get(&cache_key) {
            return Ok(Some(bmp.clone()));
        }

        let mut opened: Option<ID3D11Texture2D> = None;
        // SAFETY: `front.share_handle` is a live KMT shared handle from `front._texture`.
        if let Err(err) = unsafe { host_d3d.OpenSharedResource(front.share_handle, &mut opened) } {
            self.log_d2d_err("OpenSharedResource", err);
            return Err(());
        }
        let Some(shared_tex) = opened else {
            return Err(());
        };
        let shared_surf: IDXGISurface = match shared_tex.cast() {
            Ok(s) => s,
            Err(err) => {
                self.log_d2d_err("cast::<IDXGISurface>", err);
                return Err(());
            }
        };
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
        // SAFETY: `shared_surf` belongs to `dc`'s D3D11 device and `props` is valid.
        let bmp = match unsafe { dc.CreateBitmapFromDxgiSurface(&shared_surf, Some(&props)) } {
            Ok(b) => b,
            Err(err) => {
                self.log_d2d_err("CreateBitmapFromDxgiSurface", err);
                return Err(());
            }
        };
        self.d2d_cache.insert(cache_key, bmp.clone());
        Ok(Some(bmp))
    }

    fn log_d2d_err(&mut self, step: &str, err: windows::core::Error) {
        if !self.logged_d2d_error {
            self.logged_d2d_error = true;
            log::warn!("iptv mpv angle: D2D shared bitmap {step} failed: {err}");
        }
    }
}

impl Drop for AngleContext {
    fn drop(&mut self) {
        self.destroy_targets();
        // SAFETY: unbind current context, then destroy only this player's
        // dummy surface and context. `release_shared_display` terminates the
        // shared display only once it is retired and zero contexts remain.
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
        release_shared_display(self.display);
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
        // SAFETY: `display` is initialized, `attribs` is `EGL_NONE`-terminated, outputs are valid.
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
pub(super) fn test_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_USAGE_STAGING,
    };

    const GL_SCISSOR_TEST: u32 = 0x0C11;

    fn read_front_pixel_bgra(ctx: &AngleContext, x: usize, y: usize) -> [u8; 4] {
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
        // SAFETY: serialized by `test_lock()`; staging texture matches `front._texture` dims.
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
            let row = mapped.RowPitch as usize;
            let base = mapped.pData.cast::<u8>().add(y * row + x * 4);
            let px = std::slice::from_raw_parts(base, 4);
            let out = [px[0], px[1], px[2], px[3]];
            imm.Unmap(&staging, 0);
            out
        }
    }

    fn clear_current(ctx: &AngleContext, r: f32, g: f32, b: f32, a: f32) {
        // SAFETY: GLES entry points called with `ctx` current on this thread.
        unsafe {
            let clear_color: unsafe extern "system" fn(f32, f32, f32, f32) =
                dll_sym(ctx.lib.gles_mod, c"glClearColor").expect("glClearColor");
            let clear: unsafe extern "system" fn(u32) =
                dll_sym(ctx.lib.gles_mod, c"glClear").expect("glClear");
            clear_color(r, g, b, a);
            clear(0x4000);
        }
    }

    fn clear_split_vertical(ctx: &AngleContext, w: i32, h: i32) {
        // SAFETY: GLES entry points called with `ctx` current on this thread.
        unsafe {
            let enable: unsafe extern "system" fn(u32) =
                dll_sym(ctx.lib.gles_mod, c"glEnable").expect("glEnable");
            let disable: unsafe extern "system" fn(u32) =
                dll_sym(ctx.lib.gles_mod, c"glDisable").expect("glDisable");
            let scissor: unsafe extern "system" fn(i32, i32, i32, i32) =
                dll_sym(ctx.lib.gles_mod, c"glScissor").expect("glScissor");
            enable(GL_SCISSOR_TEST);
            // GL origin is bottom-left: y=0..h/2 is GL bottom (red), y=h/2..h is GL top (blue).
            scissor(0, 0, w, h / 2);
            clear_current(ctx, 1.0, 0.0, 0.0, 1.0);
            scissor(0, h / 2, w, h - h / 2);
            clear_current(ctx, 0.0, 0.0, 1.0, 1.0);
            disable(GL_SCISSOR_TEST);
        }
    }

    #[test]
    fn multiview_drop_preserves_first_player_and_color_order() {
        let _guard = test_lock();
        let Some(mut p1) = AngleContext::new() else {
            // Headless / no libEGL.dll staged: skip GPU test cleanly.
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

        // Player 1 resizes (e.g. PiP -> fullscreen) and renders a split pattern.
        assert!(p1.begin_frame(640, 360));
        clear_split_vertical(&p1, 640, 360);
        p1.finish_and_flip();
        assert_eq!(p1.target_size(), Some((640, 360)));

        // Verify exact BGRA byte order and vertical orientation on DXGI_FORMAT_B8G8R8A8_UNORM:
        // GL y=0..h/2 was cleared red and y=h/2..h blue; ANGLE's D3D11 client-buffer pbuffer
        // maps GL y=0 to D3D11 row 0 (top), which is why win.rs passes `FLIP_Y = 0` to libmpv.
        let top = read_front_pixel_bgra(&p1, 10, 10);
        let bottom = read_front_pixel_bgra(&p1, 10, 350);
        assert_eq!(top, [0, 0, 255, 255], "expected red top row as BGRA");
        assert_eq!(bottom, [255, 0, 0, 255], "expected blue bottom row as BGRA");
    }

    #[test]
    fn d2d_shared_bitmap_works_across_contexts_and_cache_clear() {
        use windows::Win32::Graphics::{
            Direct2D::{
                D2D1_BITMAP_OPTIONS_TARGET, D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
                D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1CreateFactory, ID2D1Factory1,
            },
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::{D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice},
            Dxgi::IDXGIDevice,
        };

        let _guard = test_lock();
        let Some(mut angle) = AngleContext::new() else {
            return;
        };

        // Create an independent D3D11 + Direct2D device (matching NSH's compositor).
        let mut host_d3d: Option<ID3D11Device> = None;
        // SAFETY: standard D3D11 device creation with valid out-pointer.
        let created = unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut host_d3d),
                None,
                None,
            )
        };
        if created.is_err() {
            return;
        }
        let host_d3d = host_d3d.expect("host D3D11 device");
        let dxgi: IDXGIDevice = host_d3d.cast().expect("IDXGIDevice");
        // SAFETY: single-threaded D2D1 factory creation.
        let factory: ID2D1Factory1 =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }
                .expect("D2D1 factory");
        // SAFETY: live factory and DXGI device.
        let d2d_dev = unsafe { factory.CreateDevice(&dxgi) }.expect("D2D1 device");

        let make_dc = || {
            // SAFETY: live D2D1 device.
            let dc = unsafe { d2d_dev.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE) }
                .expect("D2D1 dc");
            let desc = D3D11_TEXTURE2D_DESC {
                Width: 320,
                Height: 180,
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
                MiscFlags: 0,
            };
            let mut rt: Option<ID3D11Texture2D> = None;
            // SAFETY: live D3D11 device and valid target texture descriptor.
            unsafe { host_d3d.CreateTexture2D(&desc, None, Some(&mut rt)) }.expect("rt tex");
            let surf: IDXGISurface = rt.unwrap().cast().expect("IDXGISurface");
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
                ..Default::default()
            };
            // SAFETY: `surf` belongs to `dc`'s D3D11 device.
            let target = unsafe { dc.CreateBitmapFromDxgiSurface(&surf, Some(&props)) }
                .expect("target bitmap");
            // SAFETY: live `dc` and compatible target bitmap.
            unsafe { dc.SetTarget(&target) };
            dc
        };

        let dc_main = make_dc();
        let dc_pip = make_dc();

        // Cycle all 3 triple-buffered slots across both Direct2D contexts.
        for _ in 0..4 {
            assert!(angle.begin_frame(320, 180));
            clear_current(&angle, 0.2, 0.6, 0.9, 1.0);
            angle.finish_and_flip();
            let b1 = angle
                .d2d_bitmap(&dc_main)
                .expect("d2d_bitmap(main)")
                .expect("front frame");
            let b2 = angle
                .d2d_bitmap(&dc_pip)
                .expect("d2d_bitmap(pip)")
                .expect("front frame");
            // SAFETY: live D2D1 bitmaps.
            let s1 = unsafe { b1.GetPixelSize() };
            // SAFETY: live D2D1 bitmaps.
            let s2 = unsafe { b2.GetPixelSize() };
            assert_eq!((s1.width, s1.height), (320, 180));
            assert_eq!((s2.width, s2.height), (320, 180));
        }

        // Simulate `pip_sync()` clearing caches on pop-out close; main window must rebuild cleanly.
        angle.clear_d2d_cache();
        assert!(angle.d2d_cache.is_empty());
        let rebuilt = angle
            .d2d_bitmap(&dc_main)
            .expect("d2d_bitmap after cache clear")
            .expect("front frame");
        // SAFETY: live D2D1 bitmap.
        let sr = unsafe { rebuilt.GetPixelSize() };
        assert_eq!((sr.width, sr.height), (320, 180));

        // Non-bitmap target (e.g. ID2D1CommandList during NSH modal transitions or
        // filter/blend layers) must reuse the cached host D3D11 device instead of
        // returning Err(()) and triggering a permanent software fallback.
        // SAFETY: live D2D1 device context.
        let cmd_list = unsafe { dc_main.CreateCommandList() }.expect("command list");
        // SAFETY: live D2D1 device context and command list.
        unsafe { dc_main.SetTarget(&cmd_list) };
        let on_cmd_list = angle
            .d2d_bitmap(&dc_main)
            .expect("d2d_bitmap must not fail on ID2D1CommandList")
            .expect("reused cached host D3D11 device");
        // SAFETY: live D2D1 bitmap.
        let sc = unsafe { on_cmd_list.GetPixelSize() };
        assert_eq!((sc.width, sc.height), (320, 180));
    }

    /// Draws frames, each a colour of its own, as fast as the devices take them, with slow GPU work on either side. Returns how many frames
    /// the host's picture did not match.
    fn mismatched_frames(angle: &mut AngleContext, slow_host: bool) -> Option<usize> {
        use windows::Win32::Graphics::{
            Direct2D::{
                D2D1_BITMAP_OPTIONS_TARGET, D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
                D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                D2D1CreateFactory, ID2D1Factory1,
            },
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::{
                D3D11_BOX, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice,
            },
            Dxgi::IDXGIDevice,
        };
        // Enough work that either missing fence shows on a GPU. Windows' software
        // renderer would take most of a minute for it; its smaller load reliably
        // shows only a missing `ready`.
        let (width, height, count, angle_loops, host_draws) =
            match (is_software(&angle.d3d11_device), slow_host) {
                (false, false) => (1280, 720, 120, 600, 1),
                (false, true) => (1280, 720, 120, 1, 200),
                (true, false) => (256, 144, 40, 60, 1),
                (true, true) => (256, 144, 40, 1, 60),
            };
        // Primes keep the colours of nearby frames apart.
        let color = |frame: usize| [frame * 37 % 251, frame * 91 % 241, frame * 53 % 239];
        // SAFETY: serialized by `test_lock()`. Every object is live and belongs to the
        // device it is used with, GL runs with `angle` current, and `pixels` stays
        // mapped while it is read.
        unsafe {
            let mut host: Option<ID3D11Device> = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut host),
                None,
                None,
            )
            .ok()?;
            let host = host?;
            let context = host.GetImmediateContext().expect("host context");
            let texture = |columns, rows, usage, bind, cpu| {
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: columns,
                    Height: rows,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: usage,
                    BindFlags: bind,
                    CPUAccessFlags: cpu,
                    MiscFlags: 0,
                };
                let mut texture: Option<ID3D11Texture2D> = None;
                host.CreateTexture2D(&desc, None, Some(&mut texture))
                    .expect("host texture");
                texture.expect("host texture")
            };
            let target = texture(
                width as u32,
                height as u32,
                D3D11_USAGE_DEFAULT,
                (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                0,
            );
            // One pixel of each frame, read once all have been drawn: reading
            // sooner would make the devices wait for each other.
            let pixels = texture(
                1,
                count as u32,
                D3D11_USAGE_STAGING,
                0,
                D3D11_CPU_ACCESS_READ.0 as u32,
            );
            let factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).expect("D2D1 factory");
            let dc = factory
                .CreateDevice(&host.cast::<IDXGIDevice>().expect("IDXGIDevice"))
                .expect("D2D1 device")
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
                .expect("D2D1 dc");
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
                ..Default::default()
            };
            let surface: IDXGISurface = target.cast().expect("IDXGISurface");
            let bitmap = dc
                .CreateBitmapFromDxgiSurface(&surface, Some(&props))
                .expect("target bitmap");
            dc.SetTarget(&bitmap);

            assert!(angle.make_current());
            let set_color = slow_shader(angle, angle_loops);
            let draw: unsafe extern "system" fn(u32, i32, i32) =
                dll_sym(angle.lib.gles_mod, c"glDrawArrays").expect("glDrawArrays");
            let viewport: unsafe extern "system" fn(i32, i32, i32, i32) =
                dll_sym(angle.lib.gles_mod, c"glViewport").expect("glViewport");
            for frame in 0..count {
                assert!(angle.begin_frame(width, height));
                viewport(0, 0, width, height);
                set_color(color(frame).map(|c| c as f32 / 255.0));
                draw(GL_TRIANGLES, 0, 3);
                assert_eq!(angle.finish_and_flip(), angle.fences.is_none());
                dc.BeginDraw();
                let front = angle.d2d_bitmap(&dc).expect("d2d_bitmap").expect("frame");
                for _ in 0..host_draws {
                    dc.DrawBitmap(
                        &front,
                        None,
                        1.0,
                        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                        None,
                        None,
                    );
                }
                dc.EndDraw(None, None).expect("EndDraw");
                let middle = D3D11_BOX {
                    left: width as u32 / 2,
                    top: height as u32 / 2,
                    front: 0,
                    right: width as u32 / 2 + 1,
                    bottom: height as u32 / 2 + 1,
                    back: 1,
                };
                let row = frame as u32;
                context.CopySubresourceRegion(&pixels, 0, 0, row, 0, &target, 0, Some(&middle));
                context.Flush();
            }
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            context
                .Map(&pixels, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .expect("map pixels");
            let wrong = (0..count)
                .filter(|&frame| {
                    let row = mapped
                        .pData
                        .cast::<u8>()
                        .add(frame * mapped.RowPitch as usize);
                    let [b, g, r, _] = row.cast::<[u8; 4]>().read();
                    [r, g, b]
                        .into_iter()
                        .zip(color(frame))
                        .any(|(seen, drawn)| usize::from(seen).abs_diff(drawn) > 1)
                })
                .count();
            context.Unmap(&pixels, 0);
            Some(wrong)
        }
    }

    fn is_software(device: &ID3D11Device) -> bool {
        use windows::Win32::Graphics::Dxgi::{
            DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIAdapter1, IDXGIDevice,
        };
        let device: IDXGIDevice = device.cast().expect("IDXGIDevice");
        // SAFETY: a live device and its adapter.
        let desc = unsafe {
            let adapter: IDXGIAdapter1 = device.GetAdapter().expect("adapter").cast().unwrap();
            adapter.GetDesc1().expect("adapter description")
        };
        desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0
    }

    const GL_TRIANGLES: u32 = 4;

    /// Binds a program that fills the target with one colour after `loops`
    /// steps of work per pixel. Returns the function that sets the colour.
    ///
    /// # Safety
    /// `angle` is current, here and when the returned function runs.
    unsafe fn slow_shader(angle: &AngleContext, loops: u32) -> impl Fn([f32; 3]) + use<> {
        /// A triangle that covers the target.
        static CORNERS: [f32; 6] = [-1.0, -1.0, 3.0, -1.0, -1.0, 3.0];
        type Create = unsafe extern "system" fn() -> u32;
        type CreateShader = unsafe extern "system" fn(u32) -> u32;
        type Source = unsafe extern "system" fn(u32, c_int, *const *const c_char, *const c_int);
        type Name = unsafe extern "system" fn(u32);
        type Names = unsafe extern "system" fn(u32, u32);
        type Find = unsafe extern "system" fn(u32, *const c_char) -> c_int;
        type Pointer = unsafe extern "system" fn(u32, c_int, u32, u8, c_int, *const c_void);
        type Uniform = unsafe extern "system" fn(c_int, f32, f32, f32, f32);
        let gl = angle.lib.gles_mod;
        let vertex = "attribute vec2 p; void main() { gl_Position = vec4(p, 0.0, 1.0); }";
        let fragment = format!(
            "precision highp float; uniform vec4 c; void main() {{ float v = gl_FragCoord.x; \
             for (int i = 0; i < {loops}; i++) {{ v = sin(v * 1.7 + c.x); }} \
             gl_FragColor = c + vec4(v * 0.000001); }}"
        );
        // SAFETY: each type matches the GLES 2 function it names; the sources are passed
        // with their lengths and `CORNERS` is static.
        unsafe {
            let program = dll_sym::<Create>(gl, c"glCreateProgram").unwrap()();
            for (kind, source) in [(0x8B31, vertex), (0x8B30, fragment.as_str())] {
                let shader = dll_sym::<CreateShader>(gl, c"glCreateShader").unwrap()(kind);
                let (text, length) = (source.as_ptr().cast(), source.len() as c_int);
                dll_sym::<Source>(gl, c"glShaderSource").unwrap()(shader, 1, &text, &length);
                dll_sym::<Name>(gl, c"glCompileShader").unwrap()(shader);
                dll_sym::<Names>(gl, c"glAttachShader").unwrap()(program, shader);
            }
            dll_sym::<Name>(gl, c"glLinkProgram").unwrap()(program);
            dll_sym::<Name>(gl, c"glUseProgram").unwrap()(program);
            let find = dll_sym::<Find>(gl, c"glGetAttribLocation").unwrap();
            let corner = u32::try_from(find(program, c"p".as_ptr())).expect("linked program");
            let pointer = dll_sym::<Pointer>(gl, c"glVertexAttribPointer").unwrap();
            pointer(corner, 2, 0x1406, 0, 0, CORNERS.as_ptr().cast());
            dll_sym::<Name>(gl, c"glEnableVertexAttribArray").unwrap()(corner);
            let find = dll_sym::<Find>(gl, c"glGetUniformLocation").unwrap();
            let location = find(program, c"c".as_ptr());
            let uniform = dll_sym::<Uniform>(gl, c"glUniform4f").unwrap();
            move |[r, g, b]| uniform(location, r, g, b, 1.0)
        }
    }

    #[test]
    fn every_frame_reaches_direct2d_finished_and_not_overwritten() {
        let _guard = test_lock();
        // Waiting on the UI thread orders ANGLE's work only; NSH's swap chain
        // keeps the host from falling behind then.
        for (fenced, slow_host) in [(true, false), (true, true), (false, false)] {
            let Some(mut angle) = AngleContext::new() else {
                return;
            };
            if !fenced {
                angle.fences = None;
            } else if angle.fences.is_none() {
                eprintln!("no GPU fences on this system: only the fallback is tested");
                continue;
            }
            let Some(wrong) = mismatched_frames(&mut angle, slow_host) else {
                return;
            };
            assert_eq!(wrong, 0, "fenced {fenced}, slow host {slow_host}");
            assert_eq!(angle.fences.is_some(), fenced, "the fences stay in use");
        }
    }

    #[test]
    fn a_failed_fence_falls_back_to_waiting() {
        let _guard = test_lock();
        let Some(mut angle) = AngleContext::new() else {
            return;
        };
        assert!(angle.begin_frame(320, 180));
        clear_current(&angle, 1.0, 0.0, 0.0, 1.0);
        assert!(angle.stop_fences("test", &windows::core::Error::empty()));
        assert!(angle.begin_frame(320, 180));
        clear_current(&angle, 0.0, 0.0, 1.0, 1.0);
        assert!(angle.finish_and_flip(), "the UI thread waits");
        assert_eq!(read_front_pixel_bgra(&angle, 10, 10), [255, 0, 0, 255]);
    }
}
