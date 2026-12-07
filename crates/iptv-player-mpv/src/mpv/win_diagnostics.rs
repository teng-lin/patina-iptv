//! Windows' side of the frame timing ([`super::frame_timing`]). One view
//! draws a player at a time, its own or a window's `tv.pip`, so each player
//! has one trace. NSH owns the swap chain. The Direct2D target leads to it
//! for the length of a draw, and no reference is kept. Its frame statistics
//! skip most presents of a composed window, so presentation times stay null.

use nsh_platform_windows::windows;
use serde_json::json;
use windows::Win32::{
    Foundation::HWND,
    Graphics::{
        Direct2D::{ID2D1Bitmap1, ID2D1DeviceContext},
        Dxgi::IDXGISwapChain1,
        Gdi::{
            DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW, GetMonitorInfoW,
            MONITOR_DEFAULTTONEAREST, MONITORINFOEXW, MonitorFromWindow,
        },
    },
    UI::WindowsAndMessaging::{IsIconic, IsWindowVisible},
};
use windows::core::{Interface, PCWSTR};

use super::Inner;
use super::frame_timing::{self, Surface, now_us};

/// What one draw did, filled in where mpv renders.
#[derive(Default)]
pub(super) struct Drawn {
    /// A new picture of the stream reached Direct2D.
    pub fresh: bool,
    pub requested_at: i64,
    pub size: [i32; 2],
    /// How long the UI thread waited for the GPU (ANGLE without
    /// fences only).
    pub finish_us: Option<i64>,
}

#[derive(Default)]
pub(super) struct Timing {
    trace: frame_timing::Trace,
    popup: bool,
    angle: bool,
    gpu: Option<&'static str>,
    scale: f64,
    hwnd: isize,
    max_finish_us: Option<i64>,
}

impl Timing {
    /// Whether the player's draws count now.
    pub(super) fn follow(&mut self, player: &Inner) -> bool {
        if self.trace.follow(player.timed_entry()) {
            self.max_finish_us = None;
        }
        self.trace.active()
    }

    /// `dc` drew a fresh frame from `start` to now.
    pub(super) fn drew(
        &mut self,
        player: &Inner,
        dc: &ID2D1DeviceContext,
        start: i64,
        popup: bool,
        gpu: Option<&'static str>,
        drawn: &Drawn,
    ) {
        let end = now_us();
        let swap = swap_chain(dc);
        // SAFETY: a COM call on a live swap chain.
        let hwnd = swap.as_ref().and_then(|s| unsafe { s.GetHwnd() }.ok());
        // A frame drawn through a layer is still the same window's.
        let hwnd = hwnd.map_or(self.hwnd, |hwnd| hwnd.0 as isize);
        if self.popup != popup || self.hwnd != hwnd {
            // Another window: its cadence is its own.
            self.trace.restart();
            self.max_finish_us = None;
        }
        let (mut dpi, mut dpi_y) = (96.0, 96.0);
        // SAFETY: a live Direct2D device context on the UI thread.
        unsafe { dc.GetDpi(&mut dpi, &mut dpi_y) };
        self.popup = popup;
        self.hwnd = hwnd;
        self.scale = f64::from(dpi) / 96.0;
        self.angle = gpu.is_some();
        self.gpu = gpu.or(Some("software"));
        if !self.trace.has_drawn() {
            // The baseline: waits while tuning or hidden are not this window's.
            player.waker.frame_request.take_main_wait();
        }
        self.trace.drew(start, end, drawn.requested_at, drawn.size);
        self.max_finish_us = self.max_finish_us.max(drawn.finish_us);
    }

    /// Logs the last second (the UI timer's tick).
    pub(super) fn report(&mut self, player: &Inner) {
        if !self.follow(player) || !self.trace.has_drawn() {
            return;
        }
        let request = &player.waker.frame_request;
        let main_wait = request.take_main_wait();
        let hwnd = HWND(self.hwnd as *mut _);
        // SAFETY: queries that fail for a window that is gone.
        let hidden = self.hwnd != 0
            && unsafe { !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() };
        if hidden {
            self.trace.restart();
            self.max_finish_us = None;
            return;
        }
        let Some(mut record) = self.trace.report(
            now_us(),
            player.id,
            request.pending_since(),
            &Surface {
                popup: self.popup,
                gpu: self.gpu,
                scale: Some(self.scale),
                refresh_millihz: refresh_millihz(hwnd),
            },
        ) else {
            return;
        };
        record["presentations_reported"] = json!(null);
        record["renderer"] = json!(if self.angle { "angle" } else { "software" });
        record["max_request_to_ui_us"] = json!(main_wait);
        record["max_gpu_finish_us"] = json!(self.max_finish_us.take());
        frame_timing::log(&record);
    }
}

/// The swap chain whose back buffer `dc` draws into. None while NSH draws
/// into a layer or a command list.
fn swap_chain(dc: &ID2D1DeviceContext) -> Option<IDXGISwapChain1> {
    // SAFETY: COM calls on the live draw context and its target.
    unsafe {
        let target = dc.GetTarget().ok()?.cast::<ID2D1Bitmap1>().ok()?;
        target.GetSurface().ok()?.GetParent().ok()
    }
}

fn refresh_millihz(hwnd: HWND) -> Option<i64> {
    if hwnd.is_invalid() {
        return None;
    }
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let mut mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    // SAFETY: both structures carry their sizes, and the device name GDI
    // wrote is NUL-terminated.
    let known = unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, (&raw mut info).cast()).as_bool()
            && EnumDisplaySettingsW(
                PCWSTR(info.szDevice.as_ptr()),
                ENUM_CURRENT_SETTINGS,
                &mut mode,
            )
            .as_bool()
    };
    // 0 and 1 stand for the hardware's default rate.
    (known && mode.dmDisplayFrequency > 1).then(|| i64::from(mode.dmDisplayFrequency) * 1000)
}
