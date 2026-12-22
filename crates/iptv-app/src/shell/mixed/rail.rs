use super::session::{Panel, Sessions, Stamp};
use crate::guide::rail::{ActionState, Model, RailFrame};
use crate::kit::facts::TouchHook;
use nsh_core::prelude::*;

#[derive(JsObject)]
pub struct RailCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

impl Panel for Model {
    type Projection = RailFrame;
    type Frame = RailFrame;

    fn visible(self) -> bool {
        // The rail belongs to the Guide mount, even while the Guide is covered.
        true
    }

    fn project(self) -> RailFrame {
        Model::frame(self)
    }

    fn frame(projection: &RailFrame, _: Stamp) -> RailFrame {
        projection.clone()
    }
}

// Pointer/keyboard paint and the rail's geometry can change during a click.
// Only eligibility, destinations and mount lifetime version the command.
#[derive(Clone, Copy)]
struct Actions(Model);

impl Panel for Actions {
    type Projection = ActionState;
    type Frame = Option<Stamp>;

    fn visible(self) -> bool {
        true
    }

    fn project(self) -> ActionState {
        self.0.actions()
    }

    fn frame(_: &ActionState, stamp: Stamp) -> Self::Frame {
        Some(stamp)
    }
}

pub(crate) fn bind(surface: usize, model: Model, touch: TouchHook) {
    Sessions::bind(surface, model, None);
    Sessions::bind(surface, Actions(model), Some(touch));
}

fn frame_for(surface: u32) -> Memo<RailFrame> {
    let visual = Sessions::<Model>::frame(surface);
    let actions = Sessions::<Actions>::frame(surface);
    computed(move || {
        let Some(stamp) = actions.get() else {
            return RailFrame::default();
        };
        RailFrame {
            surface: stamp.surface,
            mount: stamp.mount,
            version: stamp.version,
            ..visual.get()
        }
    })
}

fn press(command: RailCommand) {
    Sessions::<Actions>::send(
        Stamp {
            surface: command.surface,
            mount: command.mount,
            version: command.version,
        },
        |projection| {
            let item = projection.destination(command.action)?;
            Some(move |actions: Actions| actions.0.activate(item))
        },
    );
}

#[module]
pub struct RailPilot;

#[module]
impl RailPilot {
    pub fn frame(surface: u32, _cx: &mut ModuleCx) -> Memo<RailFrame> {
        frame_for(surface)
    }

    pub fn press(command: RailCommand, _cx: &mut ModuleCx) {
        press(command);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::facts::{InputFacts, Kit, ThemeFacts};
    use crate::stores::guide::{FocusStep, GuideHooks, GuideStore};
    use crate::{Input, theme::Theme};
    use iptv_core::guide::SyntheticSchedule;
    use iptv_presentation::browse::{Columns, RailItem};
    use iptv_presentation::lists::{ChannelList, FIRST_GROUP, ListView, VisibleEntries};
    use nsh_core::element::{Root, create_root};
    use std::rc::Rc;

    fn mount(
        items: Signal<Vec<RailItem>>,
        input: Signal<Input>,
        covered: Signal<bool>,
        hits: Signal<Vec<RailItem>>,
    ) {
        crate::kit::viewport::provide(Size::default());
        let list = Rc::new(ChannelList::new(0, Vec::new()));
        let store = GuideStore::new(
            list.clone(),
            GuideHooks {
                rail_items: Rc::new(move || items.get()),
                tap_rail: Rc::new(move |index| {
                    let destination = items.with_untracked(|items| items[index]);
                    hits.update(|hits| hits.push(destination));
                }),
                ..GuideHooks::default()
            },
        );
        store.step_focus(
            &Columns {
                entries: VisibleEntries::new(0, [false; FIRST_GROUP]),
                rail: &items.get_untracked(),
                back_to_now: false,
            },
            &ListView::new(Rc::new(SyntheticSchedule), list),
            FocusStep::OpenRail(Some(RailItem::Settings)),
        );
        let kit = Kit::new(
            ThemeFacts::new(signal(Theme::default())),
            InputFacts::new(input),
        );
        bind(
            0,
            Model::mount(store, kit, move || !covered.get()),
            TouchHook::new(|| {}),
        );
    }

    fn press_row(frame: &RailFrame, action: u32) {
        press(RailCommand {
            surface: frame.surface,
            mount: frame.mount,
            version: frame.version,
            action,
        });
    }

    #[test]
    fn rail_press_survives_hover_paint_and_rejects_stale_destination_or_owner() {
        let config = nsh_engine::EngineConfig::new(Root::of::<RailCommandFixture>());
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        app.wait_for("text:Rail commands verified").unwrap();
    }

    #[component]
    fn RailCommandFixture() -> impl IntoElement {
        let (root, (items, input, covered, hits, peer_hits, frame)) = create_root(|| {
            (
                signal(vec![RailItem::Tv, RailItem::Sports, RailItem::Settings]),
                signal(Input::Keys),
                signal(false),
                signal(Vec::new()),
                signal(Vec::new()),
                frame_for(0),
            )
        });
        let (old_owner, ()) = create_root(|| mount(items, input, covered, hits));
        let before_hover = frame.get_untracked();
        let settings = before_hover.rows[2].action;

        input.set(Input::Pointer);
        let after_hover = frame.get_untracked();
        assert_ne!(
            before_hover.rows[2].background,
            after_hover.rows[2].background
        );
        press_row(&before_hover, settings);
        assert_eq!(hits.get_untracked(), [RailItem::Settings]);

        items.set(vec![RailItem::Settings, RailItem::Tv]);
        press_row(&after_hover, after_hover.rows[1].action);
        press_row(&after_hover, settings);
        assert_eq!(hits.get_untracked(), [RailItem::Settings]);
        let reordered = frame.get_untracked();
        assert_eq!(reordered.rows[0].action, settings);
        press_row(&reordered, settings);
        assert_eq!(hits.get_untracked(), [RailItem::Settings; 2]);

        nsh_core::element::batch(|| {
            covered.set(true);
            press_row(&reordered, settings);
            covered.set(false);
        });
        press_row(&reordered, settings);
        assert_eq!(hits.get_untracked(), [RailItem::Settings; 2]);
        let current = frame.get_untracked();
        press_row(&current, settings);
        assert_eq!(hits.get_untracked(), [RailItem::Settings; 3]);

        let (replacement_owner, ()) = create_root(|| mount(items, input, covered, peer_hits));
        old_owner.dispose();
        press_row(&current, settings);
        assert_eq!(hits.get_untracked(), [RailItem::Settings; 3]);
        assert!(peer_hits.get_untracked().is_empty());
        press_row(&frame.get_untracked(), settings);
        assert_eq!(peer_hits.get_untracked(), [RailItem::Settings]);
        replacement_owner.dispose();
        root.dispose();
        text("Rail commands verified")
    }
}
