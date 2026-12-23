//! App-level shell: root component, Back dispatch, input routing, context
//! menus, choosers, overlays, desktop window chrome, and startup/exit views.

pub(crate) mod app;
pub(crate) mod back;
pub(crate) mod chooser;
pub(crate) mod confirmation;
pub(crate) mod desktop;
pub(crate) mod exit_confirmation;
#[cfg(feature = "mixed-screens")]
pub(crate) mod group_browser;
pub(crate) mod input;
pub(crate) mod keymap;
pub(crate) mod menu_view;
#[cfg(feature = "mixed-screens")]
pub mod mixed;
pub(crate) mod overlays;
pub(crate) mod ports;
pub(crate) mod remote_editor;
pub(crate) mod startup_recovery_view;
pub(crate) mod startup_view;

#[cfg(feature = "mixed-screens")]
mod screen_host;
#[cfg(feature = "mixed-screens")]
mod services;
