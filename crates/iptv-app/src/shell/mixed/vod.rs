//! NSH transport for the VOD detail header/info and ordinary detail buttons
//! in the opt-in `mixed-screens` surface.
//!
//! One slot per supported surface, one mount lease per opening. Commands are
//! resolved strictly against the `(surface, mount, version)` projection that
//! emitted them and re-checked against the current item identity in Rust.

use crate::kit::facts::TouchHook;
use crate::screens::vod_view::model::{Model, Projection, VodFrame};
use nsh_core::prelude::*;

#[derive(JsObject)]
pub struct VodCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

use super::session::{Panel, Sessions, Stamp};

impl Panel for Model {
    type Projection = Projection;
    type Frame = VodFrame;
    fn visible(self) -> bool {
        Model::visible(self)
    }
    fn project(self) -> Self::Projection {
        Model::project(self)
    }
    fn frame(p: &Self::Projection, stamp: Stamp) -> Self::Frame {
        VodFrame {
            surface: stamp.surface,
            mount: stamp.mount,
            version: stamp.version,
            ..p.frame.clone()
        }
    }
}

pub(crate) fn bind(surface: usize, model: Model, touch: TouchHook) {
    Sessions::bind(surface, model, Some(touch));
}

fn dispatch(command: VodCommand) -> bool {
    let VodCommand {
        surface,
        mount,
        version,
        action,
    } = command;
    Sessions::<Model>::send(
        Stamp {
            surface,
            mount,
            version,
        },
        |p| p.resolve(action),
    )
}

#[module]
pub struct VodPilot;

#[module]
impl VodPilot {
    pub fn frame(surface: u32, _cx: &mut ModuleCx) -> Memo<VodFrame> {
        Sessions::<Model>::frame(surface)
    }
    pub fn send(command: VodCommand, _cx: &mut ModuleCx) {
        dispatch(command);
    }
}

#[cfg(test)]
mod tests {
    use iptv_presentation::vod::Control;
    use nsh_core::element::Runtime;

    use super::{Model, Sessions, VodCommand, VodFrame, bind, dispatch};
    use crate::screens::vod_view::model::{DetailAction, VodHarness, sample_movie, sample_series};

    fn current_frame(surface: usize) -> VodFrame {
        Sessions::<Model>::frame(surface as u32).get()
    }

    #[test]
    fn reactive_detail_updates_hide_sensitive_fields_and_clear_on_back_or_close() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let movie = sample_movie("m-1", "Harbor Lights", "A lighthouse keeper tracks a storm.");
        let series = sample_series("s-1", "Northern Line", "Winter railway anthology.");
        let series_key = series.key.clone();

        let harness = VodHarness::open(vec![movie, series], Some(0));
        let (touch, touches) = VodHarness::touch_hook();
        harness.owner.run(|| bind(0, harness.model, touch));

        let f1 = current_frame(0);
        assert!(f1.visible);
        assert_eq!(f1.surface, 0);
        assert_eq!(f1.title, "Harbor Lights");
        assert!(f1.metadata.contains("8.4"), "rating in metadata: {}", f1.metadata);
        assert!(f1.metadata.contains("2025"), "year in metadata: {}", f1.metadata);
        assert!(f1.metadata.contains("115 min"), "duration in metadata: {}", f1.metadata);
        assert!(f1.metadata.contains("Synthetic"), "source in metadata: {}", f1.metadata);
        assert_eq!(f1.plot, "A lighthouse keeper tracks a storm.");
        assert!(!f1.is_series);
        let action_ids: Vec<&str> = f1.actions.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(
            action_ids,
            vec!["vod-action-play", "vod-action-restart", "vod-action-block"]
        );
        assert!(
            !f1.title.contains("secret.example.invalid")
                && !f1.metadata.contains("secret.example.invalid")
                && !f1.plot.contains("secret.example.invalid")
                && !f1.metadata.contains("token="),
            "provider URLs and tokens must never enter VodFrame"
        );

        // Selecting a different title updates the mounted frame with a higher version.
        harness.select_card(series_key);
        let f2 = current_frame(0);
        assert!(f2.visible);
        assert_eq!(f2.mount, f1.mount);
        assert!(f2.version > f1.version);
        assert_eq!(f2.title, "Northern Line");
        assert!(f2.metadata.contains("9.1"), "series rating: {}", f2.metadata);
        assert!(f2.metadata.contains("2023"), "series year: {}", f2.metadata);
        assert_eq!(f2.plot, "Winter railway anthology.");
        assert!(f2.is_series);
        assert_eq!(touches.get(), 0);

        // Leaving details hides the detail header projection without touching other surfaces.
        harness.back();
        let f3 = current_frame(0);
        assert!(!f3.visible);
        assert!(f3.title.is_empty());
        assert!(f3.actions.is_empty());

        // Out-of-range surface returns an empty invisible frame.
        let out_of_range = current_frame(crate::playback::player::SURFACES + 1);
        assert!(!out_of_range.visible);
        assert!(out_of_range.title.is_empty());

        harness.close();
        harness.dispose();
    }

    #[test]
    fn detail_actions_route_through_store_preserve_focus_and_reject_stale_item_commands() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let first = sample_movie("m-alpha", "Alpha Dawn", "First plot.");
        let second = sample_movie("m-beta", "Beta Dusk", "Second plot.");
        let first_key = first.key.clone();
        let second_key = second.key.clone();

        let harness = VodHarness::open_with_trailer(
            vec![first, second],
            Some(0),
            Some("https://example.invalid/trailer".into()),
        );
        let (touch, touches) = VodHarness::touch_hook();
        harness.owner.run(|| bind(0, harness.model, touch));

        let f1 = current_frame(0);
        let trailer_btn = f1
            .actions
            .iter()
            .find(|a| a.id == "vod-action-trailer")
            .expect("trailer offered when details provide trailer");
        assert!(
            f1.actions.iter().any(|a| a.id == "vod-action-restart"),
            "restart offered"
        );
        let block_btn = f1
            .actions
            .iter()
            .find(|a| a.id == "vod-action-block")
            .expect("block offered");

        // Pressing Trailer updates control focus and opens trailer via Rust store.
        assert!(dispatch(VodCommand {
            surface: f1.surface,
            mount: f1.mount,
            version: f1.version,
            action: trailer_btn.action,
        }));
        assert_eq!(touches.get(), 1);
        assert_eq!(
            harness.state.borrow().opened_trailers,
            vec!["https://example.invalid/trailer"]
        );
        let f_after_trailer = current_frame(0);
        assert!(
            f_after_trailer
                .actions
                .iter()
                .find(|a| a.id == "vod-action-trailer")
                .is_some_and(|a| a.selected),
            "Trailer action must preserve control focus state"
        );

        // Pressing Play from beginning dispatches play(true) on the current item.
        let restart_after = f_after_trailer
            .actions
            .iter()
            .find(|a| a.id == "vod-action-restart")
            .unwrap()
            .action;
        assert!(dispatch(VodCommand {
            surface: f_after_trailer.surface,
            mount: f_after_trailer.mount,
            version: f_after_trailer.version,
            action: restart_after,
        }));
        assert_eq!(
            harness.state.borrow().plays,
            vec![(first_key.clone(), true)]
        );

        // Capture current Block command, then switch to second item.
        let f_before_switch = current_frame(0);
        let stale_block = f_before_switch
            .actions
            .iter()
            .find(|a| a.id == "vod-action-block")
            .unwrap()
            .action;
        harness.select_card(second_key.clone());
        let f_second = current_frame(0);
        assert_eq!(f_second.title, "Beta Dusk");
        assert!(f_second.version > f_before_switch.version);

        // Stale command from previous item/version must be ignored.
        assert!(!dispatch(VodCommand {
            surface: f_before_switch.surface,
            mount: f_before_switch.mount,
            version: f_before_switch.version,
            action: stale_block,
        }));
        assert!(!dispatch(VodCommand {
            surface: f1.surface,
            mount: f1.mount,
            version: f1.version,
            action: block_btn.action,
        }));
        assert_eq!(
            harness.blocked_toggles.get(),
            0,
            "stale block command must not reach second item"
        );

        // Direct delayed item check on Model::apply also rejects mismatched item key.
        assert!(
            !harness.model.apply(DetailAction {
                item_key: Some(first_key),
                control: Control::Block,
            }),
            "delayed action carrying previous item key must be rejected"
        );
        assert_eq!(harness.blocked_toggles.get(), 0);

        // Current Block command on second item succeeds.
        let current_block = f_second
            .actions
            .iter()
            .find(|a| a.id == "vod-action-block")
            .unwrap()
            .action;
        assert!(dispatch(VodCommand {
            surface: f_second.surface,
            mount: f_second.mount,
            version: f_second.version,
            action: current_block,
        }));
        assert_eq!(harness.blocked_toggles.get(), 1);

        harness.dispose();
    }

    #[test]
    fn old_mount_cleanup_and_callbacks_cannot_affect_replacement_detail_projection() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let first = VodHarness::open(
            vec![sample_movie("m-old", "Old Feature", "Old plot")],
            Some(0),
        );
        let (touch_old, touches_old) = VodHarness::touch_hook();
        first.owner.run(|| bind(0, first.model, touch_old));
        let old_frame = current_frame(0);
        let old_block = old_frame
            .actions
            .iter()
            .find(|a| a.id == "vod-action-block")
            .unwrap()
            .action;
        assert!(old_frame.visible);
        assert_eq!(old_frame.title, "Old Feature");

        // Mount replacement on the same surface before disposing the old owner.
        let replacement = VodHarness::open(
            vec![sample_movie("m-new", "New Feature", "New plot")],
            Some(0),
        );
        let (touch_new, touches_new) = VodHarness::touch_hook();
        replacement
            .owner
            .run(|| bind(0, replacement.model, touch_new));
        first.dispose();

        let new_frame = current_frame(0);
        assert!(new_frame.visible);
        assert_ne!(new_frame.mount, old_frame.mount);
        assert_eq!(new_frame.title, "New Feature");
        assert_eq!(new_frame.plot, "New plot");

        // Old mount callback must not affect replacement.
        assert!(!dispatch(VodCommand {
            surface: old_frame.surface,
            mount: old_frame.mount,
            version: old_frame.version,
            action: old_block,
        }));
        assert_eq!(touches_old.get(), 0);
        assert_eq!(touches_new.get(), 0);
        assert_eq!(replacement.blocked_toggles.get(), 0);

        replacement.dispose();
        assert!(!current_frame(0).visible);
    }
}
