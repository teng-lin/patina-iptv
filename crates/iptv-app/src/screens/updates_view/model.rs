//! Shared presenter for the native and mounted update cards.
use nsh_core::prelude::*;

use crate::kit::{
    facts::{Kit, TouchHook},
    fonts::{LIST_ITEM, LIST_SECONDARY, SECTION, TITLE},
    i18n::tr,
    scale::Scale,
    ui_kit,
};
#[cfg(feature = "mixed-screens")]
use crate::stores::updates::{PanelActionIdentity, PanelTargetKind};
use crate::stores::updates::{PanelFact, UpdatesStore};
#[cfg(feature = "mixed-screens")]
use std::cell::RefCell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum PanelAction {
    Check = 0,
    Primary = 1,
    Skip = 2,
    Later = 3,
    Cancel = 4,
    Manual = 5,
    Close = 6,
}

impl PanelAction {
    pub(super) const ORDER: [Self; 7] = [
        Self::Check,
        Self::Primary,
        Self::Manual,
        Self::Skip,
        Self::Later,
        Self::Cancel,
        Self::Close,
    ];

    fn control(self, fact: &PanelFact, back: bool) -> Option<PanelControl> {
        let (label, visible, enabled) = match self {
            Self::Check => (tr("Check for updates"), true, !fact.download_blocked),
            Self::Primary => (
                fact.primary_label,
                fact.show_primary,
                !fact.download_blocked,
            ),
            Self::Manual => (
                tr("Download package"),
                fact.show_manual_download,
                !fact.download_blocked,
            ),
            Self::Skip => (tr("Skip this version"), fact.show_skip, fact.can_cancel),
            Self::Later => (tr("Later"), true, true),
            Self::Cancel => (tr("Cancel download"), fact.show_cancel_download, true),
            Self::Close => (tr("Close"), back, true),
        };
        visible.then_some(PanelControl {
            action: self,
            label,
            enabled,
            focused: self != Self::Close && fact.focus == self as usize,
            #[cfg(feature = "mixed-screens")]
            action_version: 0,
        })
    }

    #[cfg(feature = "mixed-screens")]
    pub(crate) fn identity(self, fact: &PanelFact) -> PanelActionIdentity {
        let kind = match self {
            Self::Check => PanelTargetKind::Check,
            Self::Primary => PanelTargetKind::Primary,
            Self::Manual | Self::Skip => PanelTargetKind::Release,
            Self::Later | Self::Close => PanelTargetKind::Opening,
            Self::Cancel => PanelTargetKind::Cancel,
        };
        fact.action_identity(kind)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PanelControl {
    pub(crate) action: PanelAction,
    pub(crate) label: &'static str,
    pub(crate) enabled: bool,
    pub(crate) focused: bool,
    #[cfg(feature = "mixed-screens")]
    pub(crate) action_version: u32,
}

// Each mounted action retains its ID while its private target stays valid.
// Losing eligibility retires the ID; a later reappearance gets a fresh one.
#[cfg(feature = "mixed-screens")]
#[derive(Default)]
struct ActionVersions {
    active: [Option<(PanelActionIdentity, u32)>; PanelAction::ORDER.len()],
    next: u32,
}

#[cfg(feature = "mixed-screens")]
impl ActionVersions {
    fn version(&mut self, action: PanelAction, identity: Option<PanelActionIdentity>) -> u32 {
        let entry = &mut self.active[action as usize];
        let Some(identity) = identity else {
            *entry = None;
            return 0;
        };
        if let Some((old, version)) = entry.as_ref()
            && *old == identity
        {
            return *version;
        }
        self.next = self
            .next
            .checked_add(1)
            .expect("update action version exhausted");
        *entry = Some((identity, self.next));
        self.next
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "mixed-screens", derive(JsObject))]
pub struct UpdatesLayout {
    pub width: f32,
    pub height: f32,
    pub padding: f32,
    pub padding_y: f32,
    pub gap: f32,
    pub radius: f32,
    pub heading_margin: f32,
    pub title_size: f32,
    pub status_size: f32,
    pub body_size: f32,
    pub heading_size: f32,
    pub button_size: f32,
    pub button_height: f32,
    pub button_padding: f32,
    pub button_gap: f32,
}

impl UpdatesLayout {
    fn read(size: Scale) -> Self {
        let viewport = crate::kit::viewport::size();
        let compact = viewport.height.0 < size.of(560.0);
        Self {
            width: size.of(1040.0),
            height: if viewport.width.0 < size.of(620.0) {
                viewport.height.0
            } else {
                (viewport.height.0 * 0.7).max(size.of(540.0))
            },
            padding: size.of(24.0),
            padding_y: size.of(if compact { 12.0 } else { 24.0 }),
            gap: size.of(if compact { 6.0 } else { 8.0 }),
            radius: size.of(16.0),
            heading_margin: size.text_scaled(LIST_SECONDARY),
            title_size: size.text_px(TITLE).0,
            status_size: size.text_px(SECTION).0,
            body_size: size.text_px(LIST_SECONDARY).0,
            heading_size: size.text_px(LIST_ITEM).0,
            button_size: size.text_px(ui_kit::BUTTON).0,
            button_height: size.whole(ui_kit::TOUCH),
            button_padding: size.of(20.0),
            button_gap: size.of(12.0),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PanelProjection {
    pub(crate) fact: PanelFact,
    pub(crate) controls: Vec<PanelControl>,
    pub(crate) layout: UpdatesLayout,
    #[cfg(feature = "mixed-screens")]
    pub(crate) panel_bg: u32,
    #[cfg(feature = "mixed-screens")]
    pub(crate) keys_shown: bool,
    pub(crate) prompt_open: bool,
    pub(crate) covered: bool,
    pub(crate) title: &'static str,
    pub(crate) notes_title: &'static str,
}

impl PanelProjection {
    pub(crate) fn control(&self, action: PanelAction) -> Option<PanelControl> {
        self.controls.iter().find(|c| c.action == action).copied()
    }
}

#[derive(Clone, Copy)]
pub(crate) struct PanelModel {
    store: UpdatesStore,
    #[cfg(feature = "mixed-screens")]
    kit: Kit,
    #[cfg(feature = "mixed-screens")]
    touch: TouchHook,
    #[cfg(feature = "mixed-screens")]
    covered: Memo<bool>,
    projection: Memo<PanelProjection>,
}

impl PanelModel {
    pub(crate) fn mount(
        store: UpdatesStore,
        kit: Kit,
        touch: TouchHook,
        size: Scale,
        covered: Memo<bool>,
    ) -> Self {
        #[cfg(feature = "mixed-screens")]
        let versions = RefCell::new(ActionVersions::default());
        let projection = computed(move || {
            let fact = store.panel_fact();
            let back = kit.back_controls();
            let prompt_open = store.prompt_open();
            let covered = covered.get();
            #[cfg(feature = "mixed-screens")]
            let mut versions = versions.borrow_mut();
            let controls = PanelAction::ORDER
                .into_iter()
                .filter_map(|action| {
                    let control = action.control(&fact, back);
                    #[cfg(feature = "mixed-screens")]
                    let control = {
                        let identity = control
                            .filter(|c| c.enabled && !prompt_open && !covered)
                            .map(|_| action.identity(&fact));
                        let version = versions.version(action, identity);
                        control.map(|mut c| {
                            c.action_version = version;
                            c
                        })
                    };
                    control
                })
                .collect();
            PanelProjection {
                fact,
                controls,
                layout: UpdatesLayout::read(size),
                #[cfg(feature = "mixed-screens")]
                panel_bg: kit.with_theme(|t| t.background.panel),
                #[cfg(feature = "mixed-screens")]
                keys_shown: kit.keys_shown(),
                prompt_open,
                covered,
                title: tr("App updates"),
                notes_title: tr("Release notes"),
            }
        });
        #[cfg(not(feature = "mixed-screens"))]
        let _ = touch;
        Self {
            store,
            #[cfg(feature = "mixed-screens")]
            kit,
            #[cfg(feature = "mixed-screens")]
            touch,
            #[cfg(feature = "mixed-screens")]
            covered,
            projection,
        }
    }

    pub(crate) fn projection(self) -> Memo<PanelProjection> {
        self.projection
    }

    pub(super) fn activate(self, action: PanelAction) {
        if action == PanelAction::Close {
            self.store.close();
        } else {
            self.store.activate_panel(action as usize);
        }
    }

    #[cfg(feature = "mixed-screens")]
    pub(crate) fn visible(self) -> bool {
        self.store.is_open()
    }

    #[cfg(feature = "mixed-screens")]
    pub(crate) fn scroll(self) -> ui_kit::FocusScroll {
        self.store.notes_scroll()
    }

    /// Revalidate against the live owner after a possibly queued JS event. A
    /// shared discovery result may have changed even before its frame renders.
    #[cfg(feature = "mixed-screens")]
    pub(crate) fn dispatch(self, expected: PanelActionIdentity, action: PanelAction) {
        if !self.store.is_open() || self.store.prompt_open() || self.covered.get_untracked() {
            return;
        }
        let fact = self.store.panel_fact();
        if action.identity(&fact) != expected
            || !action
                .control(&fact, self.kit.back_controls())
                .is_some_and(|c| c.enabled)
        {
            return;
        }
        self.touch.notify();
        self.activate(action);
    }
}
