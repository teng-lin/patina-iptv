//! Window presentation handles (`Ui`, `SharedUi`, and per-domain sub-handles)
//! and small view helpers shared across the app.

use nsh_core::prelude::*;

use crate::guide::Program;
use crate::theme;
use crate::wiring::runtime_owner::schedule;
use crate::wiring::settings_wiring;

/// The last kind of input (`iptv_presentation::input_mode`): the focus fill and key
/// hints only show for keys, as in Android's touch mode.
pub use iptv_presentation::input_mode::InputMode as Input;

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
}

#[derive(Clone, Copy)]
pub(crate) struct GuideUi {}

#[derive(Clone, Copy)]
pub(crate) struct PlaybackUi {}

#[derive(Clone, Copy)]
pub(crate) struct ScreensUi {}

impl Ui {
    /// Allocate a window presentation handle bound to the current NSH `Owner`.
    pub(crate) fn new() -> Self {
        Self {
            owner: Owner::current(),
            guide: GuideUi {},
            playback: PlaybackUi {},
            screens: ScreensUi {},
        }
    }

    /// Tracks the programs on screen: a new schedule or a day paged in.
    /// The value changes with either.
    pub fn guide_data(&self) -> u64 {
        crate::root::shared::guide_data(self.owner)
    }

    pub fn keys_shown(&self) -> bool {
        crate::root::chrome::keys_shown(self.owner)
    }

    /// Read-only presentation facts for views that do not take whole `Ui`.
    pub(crate) fn kit(&self) -> crate::kit::facts::Kit {
        crate::root::chrome::kit(self.owner)
    }

    /// A touch or a click on any control: touch or pointer mode, whichever
    /// made the press.
    pub fn touched(&self) {
        let ui = *self;
        crate::root::chrome::touched(self.owner, self.top_overlay(), move || {
            crate::playback::browse_playback::activity(ui);
        });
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
        crate::root::chrome::back_controls(self.owner)
    }

    /// A foreground UI surface color. In guide mode the opaque colors are
    /// drawn by the backdrop *under* the video layer (`panels::backdrop`), so
    /// the foreground is clear and the preview rectangle shows the video; in
    /// overlay mode it tints the full-screen video.
    pub fn surface(&self, rgb_hex: u32) -> Rgba {
        let alpha = match crate::root::chrome::mode(self.owner) {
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
