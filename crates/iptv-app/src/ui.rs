//! Window presentation handles (`Ui`, `SharedUi`, and per-domain sub-handles)
//! and small view helpers shared across the app.

use std::rc::Rc;

use nsh_core::prelude::*;

use crate::guide::Program;
use crate::kit::{mode, overlay::Overlay, ui_kit};
use crate::playback::{browse_playback, external_player};
use crate::shell::{desktop, startup_view};
use crate::theme::{self, Theme};
#[cfg(feature = "test-support")]
use crate::wiring::performance_probe;
use crate::wiring::runtime_owner::schedule;
use crate::wiring::settings_wiring;

/// The last kind of input (`iptv_presentation::input_mode`): the focus fill and key
/// hints only show for keys, as in Android's touch mode.
pub use iptv_presentation::input_mode::InputMode as Input;

/// A pointer went down: a finger, or a mouse, trackpad or pen. Recorded at
/// the root as the touch starts, before the pressed control hears the press.
pub(crate) fn pointer_down(chrome: ChromeUi, e: &nsh_core::TouchEvent) {
    if e.phase != nsh_core::TouchPhase::Start {
        return;
    }
    if let Some(p) = e.points.iter().find(|p| p.changed) {
        let finger = p.pointer_type == PointerType::Touch;
        chrome.last_press.set(Input::of_press(finger));
    }
}

/// The pointer is what the viewer uses now: Pointer mode, without the
/// side effects of a press ([`Ui::touched`]).
pub(crate) fn pointer_input(chrome: ChromeUi) {
    if chrome.input.get_untracked() != Input::Pointer {
        chrome.last_press.set(Input::Pointer);
        chrome.input.set(Input::Pointer);
    }
}

/// How the UI sits over the video layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    /// Opaque guide; video in the preview rectangle.
    Guide,
    /// Full-screen video under a translucent guide.
    Overlay,
    /// Full-screen video, no UI.
    Fullscreen,
}

/// What the player is showing for the playing channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Playback {
    Live,
    /// An archived program (its start in guide minutes), from `offset`
    /// seconds into it.
    CatchUp {
        start: i32,
        offset: i32,
    },
}

/// Keys handled and handler time, for the status line and logcat.
#[derive(Clone, Copy, PartialEq, Default)]
pub struct Stats {
    pub keys: u64,
    pub last_us: u128,
    pub max_us: u128,
}

/// One window's presentation. Copying handles is only for regions of that window;
/// a new window must allocate fresh state through `Ui::new`.
#[derive(Clone, Copy)]
pub struct Ui {
    /// Owns work that must survive changes to controls inside this window.
    pub(crate) owner: Owner,
    #[allow(dead_code)]
    pub(crate) guide: GuideUi,
    pub(crate) playback: PlaybackUi,
    pub(crate) screens: ScreensUi,
    pub(crate) chrome: ChromeUi,
}

#[derive(Clone, Copy)]
pub(crate) struct GuideUi {}

#[derive(Clone, Copy)]
pub(crate) struct PlaybackUi {}

#[derive(Clone, Copy)]
pub(crate) struct ScreensUi {}

#[derive(Clone, Copy)]
pub(crate) struct ChromeUi {
    pub input: Signal<Input>,
    /// What the last pointer press was made with ([`Ui::touched`] reads it).
    pub last_press: Signal<Input>,
    pub mode: mode::Mode,
    pub stats: Signal<Stats>,
    #[cfg(feature = "test-support")]
    pub(crate) performance: Signal<Option<performance_probe::Probe>>,
    /// The question before quitting during a capture, with its focused
    /// answer (`desktop::quit_confirm`).
    pub(crate) quit_confirm: Signal<Option<desktop::quit_confirm::Choice>>,
    pub(crate) store_startup_failure: Signal<Option<startup_view::StoreFailure>>,
    pub(crate) store_failure_scroll: ui_kit::FocusScroll,
    /// A Long Back acted: the platform's Back on its release is swallowed
    /// (`input.rs`).
    pub back_guard: Signal<iptv_nav::BackGuard>,
    pub(crate) exit_deadline: Signal<Option<u64>>,
    /// Side effects wired by `Ui::new` when any control is touched or clicked.
    on_touch: Stored<Option<Rc<dyn Fn()>>>,
}

impl ChromeUi {
    pub(crate) fn keys_shown(&self) -> bool {
        self.input.get().key_hints()
    }

    /// Visible ways back (`iptv_presentation::input_mode::InputMode::back_controls`):
    /// always on tablets and desktops, including after a keyboard is used;
    /// on TVs and terminals only once touch or a pointer is used.
    pub(crate) fn back_controls(&self) -> bool {
        // NSH's idiom is untracked. Re-evaluate when the window changes form.
        let _ = crate::kit::viewport::size();
        let remote_back = matches!(
            idiom(),
            nsh_core::platform::Idiom::Tv | nsh_core::platform::Idiom::Terminal
        );
        self.input.get().back_controls(remote_back)
    }

    /// A touch or a click on any control: touch or pointer mode, whichever
    /// made the press.
    pub(crate) fn touched(&self) {
        self.exit_deadline.set(None);
        if let Some(hook) = self.on_touch.with(|slot| slot.clone()) {
            hook();
        }
        self.input.set(self.last_press.get_untracked());
    }
}

impl Ui {
    /// Allocate all presentation state afresh; shared signals and native stream
    /// ownership are supplied explicitly, never inherited from another window.
    pub(crate) fn new(settings: crate::kit::facts::SettingsFacts) -> Self {
        let ui = Self {
            owner: Owner::current(),
            guide: GuideUi {},
            playback: PlaybackUi {},
            screens: ScreensUi {},
            chrome: ChromeUi {
                // Until a press reports its pointer: a finger on phones and
                // tablets, the mouse on desktops.
                last_press: signal(if crate::host::ANDROID || crate::host::IPAD {
                    Input::Touch
                } else {
                    Input::Pointer
                }),
                // A phone or tablet is touched first: no remote hints, and its
                // visible controls show, until a key is used. TVs, desktops and
                // terminals start with their keys.
                input: signal(
                    if matches!(
                        idiom(),
                        nsh_core::platform::Idiom::Phone | nsh_core::platform::Idiom::Pad
                    ) {
                        Input::Touch
                    } else {
                        Input::Keys
                    },
                ),
                mode: mode::Mode::new(settings),
                stats: signal(Stats::default()),
                #[cfg(feature = "test-support")]
                performance: signal(None),
                quit_confirm: signal(None),
                store_startup_failure: signal(None),
                store_failure_scroll: ui_kit::FocusScroll::new(),
                back_guard: signal(iptv_nav::BackGuard::default()),
                exit_deadline: signal(None),
                on_touch: stored(None),
            },
        };
        ui.chrome.on_touch.with(|slot| {
            *slot = Some(Rc::new(move || {
                // PIN entry continues the choice that opened the prompt. Dismissing
                // the prompt cancels it in `parental_view::abort`.
                if ui.top_overlay() != Some(Overlay::Parental) {
                    external_player::cancel_pending(ui.owner);
                }
                crate::root::player::command(
                    ui.owner,
                    crate::root::player::PlayerCommand::SetPendingZap(None),
                );
                browse_playback::activity(ui);
                crate::root::guide::command(ui.owner, crate::root::guide::GuideCommand::ClaimRow);
            }));
        });
        ui
    }

    /// Tracks the programs on screen: a new schedule or a day paged in.
    /// The value changes with either.
    pub fn guide_data(&self) -> u64 {
        crate::root::shared::guide_data(self.owner)
    }

    pub fn keys_shown(&self) -> bool {
        self.chrome.keys_shown()
    }

    /// Read-only presentation facts for views that do not take whole `Ui`.
    pub(crate) fn kit(&self) -> crate::kit::facts::Kit {
        let theme = crate::root::shared::theme_facts(self.owner)
            .unwrap_or_else(|| crate::kit::facts::ThemeFacts::new(signal(Theme::default())));
        crate::kit::facts::Kit::new(theme, self.chrome.input)
    }

    /// A touch or a click on any control: touch or pointer mode, whichever
    /// made the press.
    pub fn touched(&self) {
        self.chrome.touched();
    }

    /// Whether lists are edited by dragging with visible Save and Cancel
    /// (tablets and desktops) rather than by OK, the arrows and Back asking
    /// to save (TVs and terminals). A property of the host, not of the last
    /// input: an editing session keeps one model however it is driven.
    pub fn drag_editing(&self) -> bool {
        !matches!(
            idiom(),
            nsh_core::platform::Idiom::Tv | nsh_core::platform::Idiom::Terminal
        )
    }

    /// Visible ways back (`iptv_presentation::input_mode::InputMode::back_controls`):
    /// always on tablets and desktops, including after a keyboard is used;
    /// on TVs and terminals only once touch or a pointer is used.
    pub fn back_controls(&self) -> bool {
        self.chrome.back_controls()
    }

    /// A foreground UI surface color. In guide mode the opaque colors are
    /// drawn by the backdrop *under* the video layer (`panels::backdrop`), so
    /// the foreground is clear and the preview rectangle shows the video; in
    /// overlay mode it tints the full-screen video.
    pub fn surface(&self, rgb_hex: u32) -> Rgba {
        let alpha = match self.chrome.mode.get() {
            // `appearance.ui_transparency`
            ViewMode::Overlay => theme::overlay_alpha(&settings_wiring::read(self.owner)),
            ViewMode::Guide | ViewMode::Fullscreen => 0x00,
        };
        tint(rgb_hex, alpha)
    }

    /// Milliseconds since the app started, on the engine's clock (a
    /// test's manual clock moves it with the timers).
    pub fn now_ms(&self) -> u64 {
        crate::root::shared::now_ms(self.owner)
    }
}

/// Whether `program` on `channel` is inside the channel's catch-up window
/// at guide minute `now`.
pub fn in_archive(channel: usize, program: Program, now: i32) -> bool {
    program.end <= now && program.can_replay(now, schedule().catchup_days(channel))
}

/// `0xRRGGBB` with alpha, as an NSH color.
pub fn tint(rgb_hex: u32, alpha: u8) -> Rgba {
    rgba(theme::with_alpha(rgb_hex, alpha))
}

pub fn channel_name(ch: usize) -> String {
    schedule().channel_name(ch)
}
