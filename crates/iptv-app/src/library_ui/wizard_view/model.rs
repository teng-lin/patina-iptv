//! Display-only setup frames. Editable fields and their contents never enter
//! a projection. Only an opted-in step binding can host native fields.

use iptv_presentation::wizard::{Target, WizardEvent};
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::i18n::tr;
use crate::kit::wizard_words as words;
use crate::stores::wizard::{WizardScreen, WizardStore};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Tap(Target),
}

#[derive(Clone, Copy)]
pub(crate) struct Model {
    store: WizardStore,
    kit: Option<Kit>,
    covered: Option<Memo<bool>>,
    step: Option<(WizardScreen, TouchHook)>,
}

impl Model {
    pub(crate) fn mount(store: WizardStore) -> Self {
        Self {
            store,
            kit: None,
            covered: None,
            step: None,
        }
    }

    pub(crate) fn with_cover(mut self, covered: impl Fn() -> bool + 'static) -> Self {
        self.covered = Some(computed(covered));
        self
    }

    pub(crate) fn with_kit(mut self, kit: Kit) -> Self {
        self.kit = Some(kit);
        self
    }

    pub(crate) fn with_step(mut self, screen: WizardScreen, touch: TouchHook) -> Self {
        self.step = Some((screen, touch));
        self
    }

    pub(crate) fn visible(self) -> bool {
        !self.store.is_editing()
            && match self.step {
                Some((screen, _)) => self.store.screen() == Some(screen),
                None => matches!(
                    self.store.screen(),
                    Some(WizardScreen::Empty | WizardScreen::ChooseType)
                ),
            }
    }

    pub(crate) fn offers_fields(self) -> bool {
        matches!(self.step, Some((WizardScreen::Form(_), _))) && self.kit.is_some()
    }

    pub(crate) fn render_fields(self, current: impl Fn() -> bool + 'static) -> AnyElement {
        let (Some((WizardScreen::Form(kind), touch)), Some(kit)) = (self.step, self.kit) else {
            return view().into_element();
        };
        let valid: Box<dyn Fn() -> bool> =
            Box::new(move || current() && !self.covered.is_some_and(|cover| cover.get()));
        super::fields(
            self.store,
            kit,
            touch,
            kind,
            super::Scale::new(),
            super::FieldHost::Embedded(stored(valid)),
        )
        .into_element()
    }

    pub(crate) fn apply(self, action: Action) -> bool {
        if !self.visible() || self.covered.is_some_and(|cover| cover.get()) {
            return false;
        }
        match action {
            Action::Tap(target) => {
                self.store.send(WizardEvent::Tap(target));
                true
            }
        }
    }

    pub(crate) fn paint_focus(self, frame: &mut WizardFrame) {
        let succeeded = matches!(self.step, Some((WizardScreen::Succeeded, _)));
        let show = !(succeeded && self.covered.is_some_and(|cover| cover.get()))
            && self.kit.is_none_or(|kit| super::show_focus(kit, succeeded));
        for row in &mut frame.rows {
            row.focused &= show;
        }
        for action in &mut frame.actions {
            action.focused &= show;
        }
    }

    pub(crate) fn project(self) -> WizardProjection {
        if !self.visible() {
            return WizardProjection::default();
        }
        let Some(screen) = self.store.screen() else {
            return WizardProjection::default();
        };
        let focus = self.store.focus();
        let is_focused = |target: Target| focus == Some(target);

        let mut actions = Vec::new();
        let mut register = |target: Target| {
            actions.push(Action::Tap(target));
            u32::try_from(actions.len()).expect("wizard action count fits in u32")
        };

        let mut frame = WizardFrame {
            open: true,
            kicker: tr("Library setup").to_owned(),
            text_factor: crate::kit::scale::panel_type(),
            percent: -1,
            ..WizardFrame::default()
        };

        let mut button = |id: &str, title: &str, target, primary| WizardAction {
            id: id.to_owned(),
            title: title.to_owned(),
            primary,
            focused: is_focused(target),
            disabled: false,
            action: register(target),
        };
        match screen {
            WizardScreen::Empty => {
                let can_restore = self.store.can_restore();
                let can_sync = self.store.can_sync();
                frame.screen_id = "wizard-welcome".to_owned();
                frame.title = tr("Set up your library").to_owned();
                frame.subtitle = if can_restore || can_sync {
                    tr("Add a playlist from your TV provider, or bring your library over from another Patina installation.")
                        .to_owned()
                } else {
                    tr("Add a playlist from your TV provider.").to_owned()
                };

                frame.rows.push(WizardRow {
                    id: "wizard-welcome-add".to_owned(),
                    title: tr("Add a playlist").to_owned(),
                    subtitle: tr("Use a link, a file, or a provider login").to_owned(),
                    value: "›".to_owned(),
                    note: String::new(),
                    focused: is_focused(Target::AddPlaylist),
                    disabled: false,
                    action: register(Target::AddPlaylist),
                });
                if can_sync {
                    frame.rows.push(WizardRow {
                        id: "wizard-welcome-sync".to_owned(),
                        title: tr("Import from another device").to_owned(),
                        subtitle: tr(
                            "Copy playlists, favorites and history over. No account needed.",
                        )
                        .to_owned(),
                        value: "›".to_owned(),
                        note: String::new(),
                        focused: is_focused(Target::SyncDevice),
                        disabled: false,
                        action: register(Target::SyncDevice),
                    });
                }
                if can_restore {
                    frame.rows.push(WizardRow {
                        id: "wizard-welcome-restore".to_owned(),
                        title: tr("Restore a backup").to_owned(),
                        subtitle: tr("Open a Patina or TiviMate backup").to_owned(),
                        value: "›".to_owned(),
                        note: String::new(),
                        focused: is_focused(Target::RestoreBackup),
                        disabled: false,
                        action: register(Target::RestoreBackup),
                    });
                }
                if self.store.can_explore_sports() {
                    frame.rows.push(WizardRow {
                        id: "wizard-welcome-sports".to_owned(),
                        title: tr("Explore Sports").to_owned(),
                        subtitle: tr("Browse fixtures before adding a playlist").to_owned(),
                        value: "›".to_owned(),
                        note: String::new(),
                        focused: is_focused(Target::ExploreSports),
                        disabled: false,
                        action: register(Target::ExploreSports),
                    });
                }
            }
            WizardScreen::ChooseType => {
                frame.screen_id = "wizard-source-picker".to_owned();
                frame.title = tr("Source type").to_owned();
                frame.subtitle = tr("What did your provider give you?").to_owned();

                for (idx, kind) in self.store.kinds().into_iter().enumerate() {
                    let target = Target::Kind(kind);
                    frame.rows.push(WizardRow {
                        id: format!("wizard-kind-{idx}"),
                        title: words::kind_title(kind).to_owned(),
                        subtitle: words::kind_detail(kind).to_owned(),
                        value: "›".to_owned(),
                        note: String::new(),
                        focused: is_focused(target),
                        disabled: false,
                        action: register(target),
                    });
                }
                frame.actions.push(WizardAction {
                    id: "wizard-source-back".to_owned(),
                    title: tr("Back").to_owned(),
                    primary: false,
                    focused: is_focused(Target::Back),
                    disabled: false,
                    action: register(Target::Back),
                });
            }
            WizardScreen::Form(kind) => {
                frame.screen_id = "wizard-form".to_owned();
                frame.title = tr("Add a playlist").to_owned();
                frame.subtitle = super::form_intro(kind).to_owned();
                frame.status = super::form_banner(self.store, kind)
                    .unwrap_or_default()
                    .to_owned();
                if self.store.form_state(kind).has_http_url {
                    frame.warning = super::http_warning().to_owned();
                }
                frame.actions.push(button(
                    "wizard-submit",
                    tr("Add playlist"),
                    Target::Submit,
                    true,
                ));
                frame
                    .actions
                    .push(button("wizard-back", tr("Back"), Target::Back, false));
            }
            WizardScreen::Processing => {
                let state = self.store.processing_state();
                frame.screen_id = "wizard-processing".to_owned();
                frame.title = tr("Adding the playlist").to_owned();
                frame.subtitle = words::kind_title(state.kind).to_owned();
                if state.canceling {
                    frame.status = tr("Canceling…").to_owned();
                } else {
                    frame.status = words::stage(state.progress);
                    frame.percent = state
                        .progress
                        .and_then(|p| p.percent())
                        .map_or(-1, i32::from);
                    frame.actions.push(button(
                        "wizard-cancel",
                        tr("Cancel"),
                        Target::CancelImport,
                        false,
                    ));
                }
            }
            WizardScreen::Succeeded => {
                let (title, detail, done) = super::success_copy(self.store);
                frame.screen_id = "wizard-succeeded".to_owned();
                frame.title = title.to_owned();
                frame.subtitle = detail.to_owned();
                frame.status = super::success_counts(self.store);
                frame
                    .actions
                    .push(button("wizard-done", done, Target::Done, true));
            }
            WizardScreen::Failed => {
                frame.screen_id = "wizard-failed".to_owned();
                frame.title = tr("This source cannot be used").to_owned();
                frame.status = self
                    .store
                    .failed_state()
                    .map_or("", |(kind, failure)| words::failure(kind, failure))
                    .to_owned();
                frame.actions.push(button(
                    "wizard-retry",
                    tr("Choose another type"),
                    Target::ChooseAnotherType,
                    true,
                ));
            }
        }

        if let Some(kit) = self.kit {
            kit.with_theme(|theme| {
                frame.panel_bg = format!("#{:06X}", theme.background.window);
                frame.alt_bg = format!("#{:06X}", theme.background.alt);
                frame.accent_light = format!("#{:06X}", theme.accent.light);
            });
        }

        // Keep the wizard visible behind a covering modal while retiring its commands.
        if self.covered.is_some_and(|cover| cover.get()) {
            actions.clear();
            for row in &mut frame.rows {
                row.disabled = true;
            }
            for button in &mut frame.actions {
                button.disabled = true;
            }
        }

        WizardProjection { frame, actions }
    }
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct WizardProjection {
    pub(crate) frame: WizardFrame,
    actions: Vec<Action>,
}

impl WizardProjection {
    pub(crate) fn resolve(&self, index: u32) -> Option<impl FnOnce(Model) -> bool + use<>> {
        let action = *self.actions.get(index.checked_sub(1)? as usize)?;
        Some(move |model: Model| model.apply(action))
    }
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct WizardRow {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub value: String,
    pub note: String,
    pub focused: bool,
    pub disabled: bool,
    pub action: u32,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct WizardAction {
    pub id: String,
    pub title: String,
    pub primary: bool,
    pub focused: bool,
    pub disabled: bool,
    pub action: u32,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct WizardFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub open: bool,
    pub screen_id: String,
    pub status: String,
    pub warning: String,
    pub percent: i32,
    pub kicker: String,
    pub title: String,
    pub subtitle: String,
    pub panel_bg: String,
    pub alt_bg: String,
    pub accent_light: String,
    pub text_factor: f32,
    pub rows: Vec<WizardRow>,
    pub actions: Vec<WizardAction>,
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::cell::Cell;
    use std::rc::Rc;

    use iptv_presentation::wizard::{ImportId, PlaylistDraft, PlaylistKind};
    use nsh_core::element::create_root;
    use nsh_core::prelude::Owner;

    use super::Model;
    use crate::kit::facts::TouchHook;
    use crate::stores::ports::{
        BoxFuture, ClipboardPort, KeyboardPort, NoticePort, StoreNotice, TaskPort,
    };
    use crate::stores::wizard::{
        ChosenPlaylistFile, WizardHooks, WizardImportUpdate, WizardPort, WizardScreen, WizardStore,
    };

    struct TestWizardPort;
    impl WizardPort for TestWizardPort {
        fn imports_available(&self) -> bool {
            true
        }
        fn dev_playlist_url(&self) -> Option<&'static str> {
            None
        }
        fn parental_settings_blocked(&self) -> bool {
            false
        }
        fn parental_content_closed(&self) {}
        fn fallback_playlist_name(&self) -> String {
            "Playlist".to_owned()
        }
        fn choose_playlist_file(&self) -> BoxFuture<Option<ChosenPlaylistFile>> {
            Box::pin(async { None })
        }
        fn start_import(
            &self,
            _draft: PlaylistDraft,
            _fallback_name: &str,
            _on_admitted: Box<dyn FnOnce(ImportId)>,
            _on_update: Box<dyn Fn(ImportId, WizardImportUpdate)>,
        ) -> ImportId {
            ImportId(1)
        }
        fn cancel_import(&self, _id: ImportId, _wait_for_commit: bool) {}
    }

    struct NoTasks;
    impl TaskPort for NoTasks {
        fn spawn(&self, _task: BoxFuture<()>) {}
    }

    struct QuietUi;
    impl NoticePort for QuietUi {
        fn notify(&self, _notice: StoreNotice) {}
    }
    impl KeyboardPort for QuietUi {
        fn dismiss_keyboard(&self) {}
    }
    impl ClipboardPort for QuietUi {
        fn read_text(&self) -> BoxFuture<String> {
            Box::pin(async { String::new() })
        }
    }

    pub(crate) struct WizardHarness {
        pub(crate) owner: Owner,
        pub(crate) model: Model,
    }

    impl WizardHarness {
        fn create_store() -> (Owner, WizardStore) {
            create_root(|| {
                WizardStore::new(
                    TestWizardPort,
                    NoTasks,
                    QuietUi,
                    QuietUi,
                    QuietUi,
                    WizardHooks {
                        request_settings_access: Rc::new(|done| done()),
                        restore_availability: Rc::new(|| (true, true)),
                        request_restore: Rc::new(|| {}),
                        request_sync: Rc::new(|| {}),
                        sports_available: Rc::new(|| false),
                        explore_sports: Rc::new(|| {}),
                        on_playlist_added: Rc::new(|_| {}),
                        ask_before_leaving: Rc::new(|| false),
                    },
                )
            })
        }

        pub(crate) fn open_first_run() -> Self {
            let (owner, store) = Self::create_store();
            store.open_first_run();
            Self {
                owner,
                model: Model::mount(store),
            }
        }

        pub(crate) fn open_add_picker() -> Self {
            let (owner, store) = Self::create_store();
            store.open_add();
            store.send(iptv_presentation::wizard::WizardEvent::Tap(
                iptv_presentation::wizard::Target::SourceType,
            ));
            Self {
                owner,
                model: Model::mount(store),
            }
        }

        pub(crate) fn store(&self) -> WizardStore {
            self.model.store
        }

        pub(crate) fn open_source_type(&self) {
            self.model
                .store
                .send(iptv_presentation::wizard::WizardEvent::Tap(
                    iptv_presentation::wizard::Target::SourceType,
                ));
        }

        pub(crate) fn screen(&self) -> Option<WizardScreen> {
            self.model.store.screen()
        }

        pub(crate) fn is_open(&self) -> bool {
            self.model.store.is_open()
        }

        pub(crate) fn is_form(&self) -> bool {
            matches!(self.model.store.screen(), Some(WizardScreen::Form(_)))
        }

        pub(crate) fn form_kind(&self) -> Option<PlaylistKind> {
            match self.model.store.screen() {
                Some(WizardScreen::Form(kind)) => Some(kind),
                _ => None,
            }
        }

        pub(crate) fn back(&self) -> bool {
            self.model.store.back()
        }

        pub(crate) fn touch_hook() -> (TouchHook, Rc<Cell<usize>>) {
            let count = Rc::new(Cell::new(0usize));
            let c = Rc::clone(&count);
            (TouchHook::new(move || c.set(c.get() + 1)), count)
        }

        pub(crate) fn dispose(self) {
            self.owner.dispose();
        }
    }
}
