//! What the device reports about itself, and the facts read from it: the
//! form factor, the connected input, the decoder budget, the build's host
//! and the system's clock. The native observer (`wiring::device::bridge`)
//! writes the report; `kit` and the features read the facts here, so
//! nothing below `wiring` reaches up for a platform fact.

use std::cell::Cell;

use iptv_core::capabilities::{FormFactor, Host, Input, Platform};
use iptv_player_mpv::{Display, DisplayModeProps, ModeReport};
use nsh_core::platform::Idiom;
use nsh_core::prelude::*;

/// What the host reported: nothing until it does.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Report {
    pub(crate) form_factor: Option<FormFactor>,
    pub(crate) input: Option<Input>,
    pub(crate) decoders: Option<usize>,
    /// `None` until Android explicitly identifies its distribution channel.
    pub(crate) direct_apk: Option<bool>,
    pub(crate) direct_android_build: Option<(u64, u64)>,
}

/// The display facts and the display-mode exchange: kept apart from
/// [`Report`], which is `Copy` and read by every gate.
#[derive(Clone, Copy)]
pub(crate) struct Displays {
    /// The latest `display` event; `None` until the host sends one (only
    /// Android does).
    pub(crate) facts: Signal<Option<Display>>,
    /// The latest `displayMode` event.
    pub(crate) report: Signal<Option<ModeReport>>,
    /// What the app asks the host for: the `displayMode` prop.
    pub(crate) request: Signal<DisplayModeProps>,
}

pub(crate) type Reported = (Signal<Report>, Displays, Signal<Option<String>>);

thread_local! {
    /// The observer's reports: the device report, the display's, and the name
    /// the device's user gave it.
    static REPORTED: Cell<Option<Reported>> = const { Cell::new(None) };
}

/// The observer's reports, once its view has mounted.
pub(crate) fn state() -> Option<Reported> {
    REPORTED.with(Cell::get)
}

/// Replaces the observer's reports; returns the ones it replaced.
pub(crate) fn install(next: Option<Reported>) -> Option<Reported> {
    REPORTED.replace(next)
}

/// The host now (reactive): the build's platform, with the form factor
/// and the input the device reports. Off the UI thread, and before the
/// root mounts, it is the build's ([`crate::host::BUILT`]).
pub(crate) fn host() -> Host {
    let mut host = built();
    let Some((reported, ..)) = state() else {
        return host;
    };
    if crate::host::IPAD {
        host.form_factor = match idiom() {
            Idiom::Phone => FormFactor::Phone,
            Idiom::Tv => FormFactor::Tv,
            Idiom::Mac => FormFactor::Desktop,
            _ => FormFactor::Tablet,
        };
    }
    let report = reported.get();
    if let Some(form_factor) = report.form_factor {
        host.form_factor = form_factor;
    }
    if let Some(input) = report.input {
        host.input = input;
    }
    if report.decoders.is_some() {
        host.decoders = report.decoders;
    }
    host
}

/// The form reported by the Android host, once its observer has attached.
pub(crate) fn reported_android_form() -> Option<FormFactor> {
    if built().platform != Platform::Android {
        return None;
    }
    reported()?.form_factor
}

pub(crate) fn reported() -> Option<Report> {
    Some(state()?.0.get())
}

/// Whether the system's clock counts 24 hours (reactive): Android's
/// 24-hour setting, else its locale's, and iPadOS's, as NSH receives them.
/// `None` before the root mounts and off the UI thread, where the system's
/// settings cannot be read.
pub(crate) fn system_24_hour() -> Option<bool> {
    state()?;
    Some(matches!(
        locale_settings().hour_cycle,
        nsh_core::platform::HourCycle::H23 | nsh_core::platform::HourCycle::H24
    ))
}

/// The build's host; in the headless scenarios of other platforms' gates,
/// the one `IPTV_TEST_PLATFORM` names (`android`, `ipad` or `tizen`), with
/// the form factor and input reports still applying
/// (`tests/app/record_now_hosts.rs`).
pub(crate) fn built() -> Host {
    #[cfg(feature = "test-support")]
    if let Some(name) = std::env::var_os("IPTV_TEST_PLATFORM") {
        let platform = match name.to_str() {
            Some("android") => Platform::Android,
            Some("ipad") => Platform::Ipad,
            Some("tizen") => Platform::Unknown,
            _ => panic!("IPTV_TEST_PLATFORM: android, ipad or tizen"),
        };
        return Host::of(platform);
    }
    crate::host::BUILT
}

/// A phone or a tablet: the device is held, and touched first.
pub(crate) fn handheld(form_factor: FormFactor) -> bool {
    matches!(form_factor, FormFactor::Phone | FormFactor::Tablet)
}
