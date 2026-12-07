//! Opt-in GTK draw and presentation measurements for one video surface.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::CStr;
use std::rc::Rc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::time::Duration;

use nsh_platform_linux::gtk4::{self as gtk, gdk, glib, prelude::*};
use serde_json::json;

use super::Inner;

const LOG_TARGET: &str = "iptv_player_mpv::frame_timing";
const MAX_PENDING: usize = 120;

/// mpv calls from its render thread. Keep the oldest request until GTK draws.
pub(super) struct FrameRequest {
    from_env: bool,
    // Bit 0 is the setting. The remaining bits identify each enable/disable cycle.
    mode: AtomicU64,
    requested_at: AtomicI64,
}

impl FrameRequest {
    pub(super) fn new() -> Self {
        let from_env = std::env::var("IPTV_RS_PLAYBACK_STATS").as_deref() == Ok("1");
        let request = Self {
            from_env,
            mode: AtomicU64::new(0),
            requested_at: AtomicI64::new(0),
        };
        request.set_enabled(false);
        request
    }

    pub(super) fn set_enabled(&self, setting: bool) {
        let enabled =
            (setting || self.from_env) && log::log_enabled!(target: LOG_TARGET, log::Level::Info);
        let mode = self.mode.load(Ordering::Relaxed);
        if (mode & 1 != 0) != enabled {
            self.requested_at.store(0, Ordering::Relaxed);
            self.mode.store(mode.wrapping_add(1), Ordering::Release);
        }
    }

    /// Discard timing across a pause or rebuffer, including transitions
    /// shorter than a GTK paint or the report interval.
    pub(super) fn reset(&self) {
        self.requested_at.store(0, Ordering::Relaxed);
        self.mode.fetch_add(2, Ordering::Release);
    }

    fn enabled(&self) -> bool {
        self.mode.load(Ordering::Acquire) & 1 != 0
    }

    pub(super) fn pending_since(&self) -> i64 {
        self.requested_at.load(Ordering::Relaxed)
    }

    pub(super) fn consume(&self, pending_since: i64) {
        if pending_since > 0 {
            let _ = self.requested_at.compare_exchange(
                pending_since,
                0,
                Ordering::Relaxed,
                Ordering::Relaxed,
            );
        }
    }

    pub(super) fn notify(&self) {
        if self.enabled() && self.requested_at.load(Ordering::Relaxed) == 0 {
            let _ = self.requested_at.compare_exchange(
                0,
                glib::monotonic_time(),
                Ordering::Relaxed,
                Ordering::Relaxed,
            );
        }
    }
}

pub(super) fn connect(
    area: &gtk::GLArea,
    popup: bool,
    player: impl Fn() -> Option<Rc<Inner>> + 'static,
) {
    let trace = Rc::new(RefCell::new(Trace::default()));
    let timer = Rc::new(RefCell::new(None::<glib::SourceId>));
    let player = Rc::new(player);
    let draw = trace.clone();
    let active_timer = timer.clone();
    area.connect_render(move |area, _| {
        if let Some(inner) = player() {
            let mut trace = draw.borrow_mut();
            trace.draw(&inner, area);
            if trace.last_draw.is_some() && active_timer.borrow().is_none() {
                let area = area.downgrade();
                let draw = Rc::downgrade(&draw);
                let timer = Rc::downgrade(&active_timer);
                let player = player.clone();
                *active_timer.borrow_mut() =
                    Some(glib::timeout_add_local(Duration::from_secs(1), move || {
                        if let (Some(area), Some(draw), Some(player)) =
                            (area.upgrade(), draw.upgrade(), player())
                            && draw.borrow_mut().report(&player, &area, popup)
                        {
                            return glib::ControlFlow::Continue;
                        }
                        if let Some(timer) = timer.upgrade() {
                            timer.borrow_mut().take();
                        }
                        glib::ControlFlow::Break
                    }));
            }
        }
        glib::Propagation::Stop
    });
    area.connect_unmap(move |_| {
        if let Some(source) = timer.borrow_mut().take() {
            source.remove();
        }
        *trace.borrow_mut() = Trace::default();
    });
}

#[derive(Default)]
struct Trace {
    entry: Option<i64>,
    mode: u64,
    renderer: Option<&'static str>,
    last_presentation: i64,
    window_start: i64,
    last_draw: Option<i64>,
    fresh: u32,
    framebuffer: [i32; 2],
    max_draw_gap_us: Option<i64>,
    max_wait_us: Option<i64>,
    max_draw_us: i64,
    pending: VecDeque<(gdk::FrameTimings, i64)>,
}

impl Trace {
    fn active_entry(&mut self, player: &Inner) -> Option<i64> {
        let mode = player.waker.frame_request.mode.load(Ordering::Acquire);
        let entry = if mode & 1 != 0 {
            let state = player.state.borrow();
            if player.current(&state)
                && state.playing
                && !state.paused
                && !state.buffering
                && state.seek_id == state.diagnostics_seek_ack
            {
                state.entry
            } else {
                None
            }
        } else {
            None
        };
        if self.entry != entry || self.mode != mode {
            *self = Self {
                entry,
                mode,
                renderer: self.renderer,
                ..Self::default()
            };
        }
        entry
    }

    /// Only count fresh frames of the active entry. Retained pictures and
    /// paints of the shutter do not say anything about playback cadence.
    fn draw(&mut self, player: &Inner, area: &gtk::GLArea) {
        let integer_scale = area.scale_factor();
        let width = area.width() * integer_scale;
        let height = area.height() * integer_scale;
        if self.active_entry(player).is_none() {
            player.draw(width, height);
            return;
        }
        let start = glib::monotonic_time();
        let mut requested_at = 0;
        if !player.draw_observed(width, height, Some(&mut requested_at)) {
            return;
        }
        let end = glib::monotonic_time();
        if let Some(previous) = self.last_draw.replace(start) {
            self.max_draw_gap_us = self.max_draw_gap_us.max(Some(start - previous));
            if requested_at > 0 && requested_at <= start {
                self.max_wait_us = self.max_wait_us.max(Some(start - requested_at));
            }
        }
        self.max_draw_us = self.max_draw_us.max(end - start);
        self.fresh += 1;
        self.framebuffer = [width, height];
        self.renderer.get_or_insert_with(render_gpu);
        if let Some(timing) = area.frame_clock().and_then(|clock| clock.current_timings())
            && self
                .pending
                .back()
                .is_none_or(|(previous, _)| previous.frame_counter() != timing.frame_counter())
        {
            if self.pending.len() == MAX_PENDING {
                self.pending.pop_front();
            }
            self.pending.push_back((timing, start));
        }
        if self.window_start == 0 {
            self.window_start = start;
        }
    }

    fn report(&mut self, player: &Inner, area: &gtk::GLArea, popup: bool) -> bool {
        let Some(entry) = self.active_entry(player) else {
            return false;
        };
        let surface = area.native().and_then(|native| native.surface());
        let suspended = surface
            .as_ref()
            .and_then(|surface| surface.dynamic_cast_ref::<gdk::Toplevel>())
            .is_some_and(|window| {
                window
                    .state()
                    .intersects(gdk::ToplevelState::MINIMIZED | gdk::ToplevelState::SUSPENDED)
            });
        if !area.is_mapped() || area.width() <= 0 || area.height() <= 0 || suspended {
            *self = Self::default();
            return false;
        }
        let Some(last_draw) = self.last_draw else {
            return false;
        };
        let now = glib::monotonic_time();
        let pending_at = player.waker.frame_request.pending_since();
        let mut presentations = 0;
        let mut last_presentation = self.last_presentation;
        let mut max_draw_to_present_us = None;
        let mut max_presentation_gap_us = None;
        self.pending.retain(|(timing, start)| {
            if !timing.is_complete() {
                return true;
            }
            let presented = timing.presentation_time();
            if presented > 0 && presented >= *start {
                if presented > last_presentation {
                    if last_presentation > 0 {
                        max_presentation_gap_us =
                            max_presentation_gap_us.max(Some(presented - last_presentation));
                    }
                    last_presentation = presented;
                }
                presentations += 1;
                max_draw_to_present_us = max_draw_to_present_us.max(Some(presented - start));
            }
            false
        });
        self.last_presentation = last_presentation;
        let refresh = surface
            .as_ref()
            .and_then(|surface| {
                surface
                    .display()
                    .monitor_at_surface(surface)
                    .map(|m| m.refresh_rate())
            })
            .filter(|rate| *rate > 0);
        log::info!(target: LOG_TARGET, "{}", json!({
            "player": player.id,
            "entry": entry,
            "popup": popup,
            "window_us": now - self.window_start,
            "fresh_draws": self.fresh,
            "max_request_to_draw_us": self.max_wait_us,
            "max_draw_us": (self.fresh > 0).then_some(self.max_draw_us),
            "last_fresh_draw_age_us": now - last_draw,
            "pending_request_age_us": (pending_at > 0 && pending_at <= now).then_some(now - pending_at),
            "max_fresh_draw_gap_us": self.max_draw_gap_us,
            "presentations_reported": presentations,
            "max_draw_to_present_us": max_draw_to_present_us,
            "max_presentation_gap_us": max_presentation_gap_us,
            "render_gpu": self.renderer,
            "surface_scale": surface.as_ref().map(gdk::Surface::scale),
            "refresh_millihz": refresh,
            "framebuffer_px": self.framebuffer,
        }));
        self.window_start = now;
        self.fresh = 0;
        self.max_wait_us = None;
        self.max_draw_us = 0;
        self.max_draw_gap_us = None;
        true
    }
}

// Emit a fixed label rather than a free-form driver string.
fn render_gpu() -> &'static str {
    let address = super::gl::address(c"glGetString");
    if address.is_null() {
        return "unknown";
    }
    // SAFETY: the GL context is current during the render signal. The resolved
    // address has the GL signature and its non-null result is NUL-terminated.
    let renderer = unsafe {
        let get: unsafe extern "C" fn(u32) -> *const std::ffi::c_char =
            std::mem::transmute(address);
        let name = get(0x1F01); // GL_RENDERER
        if name.is_null() {
            return "unknown";
        }
        CStr::from_ptr(name).to_string_lossy().to_ascii_lowercase()
    };
    for (needle, gpu) in [
        ("llvmpipe", "software"),
        ("softpipe", "software"),
        ("nvidia", "nvidia"),
        ("nouveau", "nvidia"),
        ("intel", "intel"),
        ("radeon", "amd"),
        ("amd", "amd"),
        ("apple", "apple"),
    ] {
        if renderer.contains(needle) {
            return gpu;
        }
    }
    "unknown"
}
