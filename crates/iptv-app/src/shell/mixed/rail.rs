use super::session::{Panel, Sessions, Stamp};
use crate::guide::rail::{ActionState, Model};
use crate::kit::facts::TouchHook;
use crate::kit::navigation_rail::RailFrame;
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

// A collapse can leave the ordinary row stamp unchanged. Remember an observed
// withdrawal even if the rail re-expands before the batch's effects run.
#[derive(PartialEq)]
struct Request {
    stamp: Stamp,
    ticket: u32,
    retired: std::cell::Cell<bool>,
}

#[derive(Clone, Copy)]
struct Dialog(Signal<Option<Request>>);

fn eligible(stamp: Stamp) -> bool {
    if Sessions::<Actions>::frame(stamp.surface).get() != Some(stamp) {
        return false;
    }
    // A guide that draws the rail itself offers pages with no native rail open.
    if crate::wiring::navigation::guide_rail() {
        return Sessions::<Actions>::inspect(stamp.surface as usize, ActionState::can_navigate)
            == Some(true);
    }
    Sessions::<Actions>::inspect(stamp.surface as usize, ActionState::can_press) == Some(true)
        && Sessions::<Model>::frame(stamp.surface).with(|frame| frame.expanded)
}

impl Dialog {
    // Check the owner even during cleanup, before the session signal clears.
    fn current(self) -> Option<(u32, u32)> {
        self.0.with(|request| {
            let request = request.as_ref()?;
            if request.retired.get() || !eligible(request.stamp) {
                request.retired.set(true);
                return None;
            }
            Some((request.stamp.mount, request.ticket))
        })
    }
}

impl Default for Dialog {
    fn default() -> Self {
        let slot = Self(signal(None));
        // Revalidate after the batch even without a JS frame subscriber.
        effect(move || {
            if slot.current().is_none() && slot.0.with_untracked(Option::is_some) {
                slot.0.set(None);
            }
        });
        slot
    }
}

#[derive(Default)]
struct Dialogs([Dialog; crate::playback::player::SURFACES]);

fn dialog(surface: usize) -> Option<Dialog> {
    try_global::<Dialogs>()?.with_untracked(|slots| slots.0.get(surface).copied())
}

fn set_destination(command: RailCommand, open: bool) {
    let Some(slot) = dialog(command.surface as usize) else {
        return;
    };
    let stamp = Stamp {
        surface: command.surface,
        mount: command.mount,
        version: command.version,
    };
    let ticket = command.action;
    if ticket == 0 || !untracked(|| eligible(stamp)) {
        return;
    }
    if open {
        slot.0.set(Some(Request {
            stamp,
            ticket,
            retired: Default::default(),
        }));
    } else if slot.0.with_untracked(|req| {
        req.as_ref()
            .is_some_and(|r| r.stamp == stamp && r.ticket == ticket)
    }) {
        slot.0.set(None);
    }
}

/// The live rail mount and JS ticket. A key release must match both.
pub(crate) fn destination_open(surface: usize) -> Option<(u32, u32)> {
    dialog(surface)?.current()
}

pub(crate) fn dismiss_destination(surface: usize) -> bool {
    let Some(slot) = dialog(surface) else {
        return false;
    };
    if untracked(|| slot.current()).is_none() {
        return false;
    }
    slot.0.set(None);
    true
}

pub(crate) fn bind(surface: usize, model: Model, touch: TouchHook) {
    Sessions::bind(surface, model, None);
    Sessions::bind(surface, Actions(model), Some(touch));
}

fn frame_for(surface: u32) -> Memo<RailFrame> {
    let slot = dialog(surface as usize);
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
            destination: slot
                .and_then(Dialog::current)
                .map_or(0, |(_, ticket)| ticket),
            ..visual.get()
        }
    })
}

fn press(command: RailCommand) {
    dispatch(command, false);
}

// A full-screen guide can offer destinations even when its native columns
// have zero width. Ordinary presses must still require a visible rail.
fn dispatch(command: RailCommand, shortcut: bool) {
    Sessions::<Actions>::send(
        Stamp {
            surface: command.surface,
            mount: command.mount,
            version: command.version,
        },
        |projection| {
            let item = projection.destination(command.action, shortcut)?;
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

    pub fn open_destination(command: RailCommand, _cx: &mut ModuleCx) {
        set_destination(command, true);
    }

    pub fn close_destination(command: RailCommand, _cx: &mut ModuleCx) {
        set_destination(command, false);
    }

    pub fn navigate(command: RailCommand, _cx: &mut ModuleCx) {
        dispatch(command, true);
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
        surface: usize,
        items: Signal<Vec<RailItem>>,
        input: Signal<Input>,
        covered: Signal<bool>,
        hits: Signal<Vec<RailItem>>,
    ) -> GuideStore {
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
                menu: iptv_presentation::browse::SectionMenu::Patina,
            },
            &ListView::new(Rc::new(SyntheticSchedule), list),
            FocusStep::OpenRail(Some(RailItem::Settings)),
        );
        let kit = Kit::new(
            ThemeFacts::new(signal(Theme::default())),
            InputFacts::new(input),
        );
        bind(
            surface,
            Model::mount(store, kit, move || !covered.get(), || true),
            TouchHook::new(|| {}),
        );
        store
    }

    #[test]
    fn full_guide_shortcuts_respect_cover_and_reject_hidden_rail_presses() {
        let config = nsh_engine::EngineConfig::new(Root::of::<ShortcutFixture>());
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        app.wait_for("text:Guide shortcuts verified").unwrap();
    }

    #[component]
    fn ShortcutFixture() -> impl IntoElement {
        let covered = signal(false);
        let hits = signal(Vec::new());
        let frame = frame_for(0);
        let store = mount(
            0,
            signal(vec![RailItem::Search, RailItem::Settings]),
            signal(Input::Keys),
            covered,
            hits,
        );
        store.command(crate::stores::guide::GuideCommand::CloseColumns { clear_hint: true });
        let shortcut = |frame: &RailFrame| {
            dispatch(
                RailCommand {
                    surface: frame.surface,
                    mount: frame.mount,
                    version: frame.version,
                    action: 0,
                },
                true,
            )
        };
        let open = frame.get_untracked();
        assert!(open.can_navigate);
        press_row(&open, 0);
        assert!(hits.get_untracked().is_empty());
        shortcut(&open);
        assert_eq!(hits.get_untracked(), [RailItem::Search]);
        covered.set(true);
        let hidden = frame.get_untracked();
        assert!(!hidden.can_navigate);
        shortcut(&hidden);
        covered.set(false);
        shortcut(&open);
        assert_eq!(hits.get_untracked(), [RailItem::Search]);
        shortcut(&frame.get_untracked());
        assert_eq!(hits.get_untracked(), [RailItem::Search; 2]);
        text("Guide shortcuts verified")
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
    fn destination_tickets_follow_the_expanded_rail_and_its_owner_per_surface() {
        let config = nsh_engine::EngineConfig::new(Root::of::<DestinationFixture>());
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        app.wait_for("text:Destination tickets verified").unwrap();
    }

    #[component]
    fn DestinationFixture() -> impl IntoElement {
        let items = signal(vec![RailItem::Tv, RailItem::Settings]);
        let input = signal(Input::Keys);
        let hits = signal(Vec::new());
        let covered = signal(false);
        let main = frame_for(0);
        let peer = frame_for(1);
        let (old, store) = create_root(|| mount(0, items, input, covered, hits));
        let (other, _) = create_root(|| mount(1, items, input, signal(false), hits));
        let send = |f: &RailFrame, action, open| {
            set_destination(
                RailCommand {
                    surface: f.surface,
                    mount: f.mount,
                    version: f.version,
                    action,
                },
                open,
            );
        };
        let first = main.get_untracked();
        send(&first, 0, true);
        assert!(destination_open(0).is_none());
        send(&peer.get_untracked(), 41, true);
        send(&first, 1, true);
        assert_eq!(main.get_untracked().destination, 1);
        send(&first, 2, true);
        send(&first, 1, false);
        input.set(Input::Pointer);
        assert_eq!(main.get_untracked().destination, 2);

        nsh_core::element::batch(|| {
            covered.set(true);
            assert!(!dismiss_destination(0));
            let hidden = main.get_untracked();
            send(&hidden, 3, true);
            assert!(destination_open(0).is_none());
            covered.set(false);
        });
        send(&first, 4, true);
        assert_eq!(main.get_untracked().destination, 0);
        let current = main.get_untracked();
        send(&current, 5, true);
        assert_eq!(destination_open(0), Some((current.mount, 5)));
        store.command(crate::stores::guide::GuideCommand::OpenGroups);
        let collapsed = main.get_untracked();
        assert!(!collapsed.expanded);
        assert_eq!(collapsed.destination, 0);
        send(&collapsed, 6, true);
        assert!(destination_open(0).is_none());

        let observed = Rc::new(std::cell::Cell::new(None));
        let (replacement, _) = create_root(|| {
            let store = mount(0, items, input, covered, hits);
            let seen = Rc::clone(&observed);
            cleanup(move || seen.set(Some(destination_open(0))));
            store
        });
        let fresh = main.get_untracked();
        assert_ne!(fresh.mount, current.mount);
        send(&current, 7, true);
        assert!(destination_open(0).is_none());
        send(&fresh, 8, true);
        old.dispose();
        send(&current, 8, false);
        assert_eq!(main.get_untracked().destination, 8);
        assert!(dismiss_destination(0));
        assert!(!dismiss_destination(0));
        send(&fresh, 9, true);
        assert_eq!(destination_open(0), Some((fresh.mount, 9)));
        replacement.dispose();
        assert_eq!(observed.get(), Some(None));
        assert!(destination_open(0).is_none());
        assert_eq!(peer.get_untracked().destination, 41);
        send(&peer.get_untracked(), 41, false);
        assert!(destination_open(1).is_none());
        assert!(hits.get_untracked().is_empty());
        other.dispose();
        text("Destination tickets verified")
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
        let (old_owner, _) = create_root(|| mount(0, items, input, covered, hits));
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

        let (replacement_owner, _) = create_root(|| mount(0, items, input, covered, peer_hits));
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
