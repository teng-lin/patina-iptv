//! Feature-local model and display-only projection for the Backup restore-review panel.
//!
//! Owns all [`BackupStore`] access. Only localized display text, sanitized
//! archive basenames (never raw paths or credentials), focus state, and
//! projection-scoped action indices cross the JS bridge.

use nsh_core::prelude::*;

use crate::kit::facts::Kit;
use crate::kit::i18n::tr;
use crate::stores::backup::{BackupStore, RestoreChoice};

/// Extracts a safe display basename across both POSIX (`/`) and Windows (`\`)
/// path separators, rejecting empty, `.`, and `..` segments.
pub(crate) fn sanitize_backup_filename(raw: &str) -> Option<String> {
    let trimmed = raw.trim_end_matches(['/', '\\']);
    let base = trimmed.rsplit(['/', '\\']).next()?;
    if base.is_empty() || base == "." || base == ".." {
        return None;
    }
    Some(base.to_owned())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Choose(u64, RestoreChoice),
}

#[derive(Clone, Copy)]
pub(crate) struct Model {
    store: BackupStore,
    kit: Option<Kit>,
    covered: Option<Memo<bool>>,
}

impl Model {
    pub(crate) fn mount(store: BackupStore) -> Self {
        Self {
            store,
            kit: None,
            covered: None,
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

    pub(crate) fn visible(self) -> bool {
        self.store.review_id().is_some()
    }

    pub(crate) fn apply(self, action: Action) -> bool {
        if self.covered.is_some_and(|cover| cover.get()) {
            return false;
        }
        match action {
            Action::Choose(id, choice) => self.store.choose(id, choice),
        }
    }

    pub(crate) fn paint_focus(self, frame: &mut BackupFrame) {
        let keys_shown = self.kit.is_none_or(|kit| kit.keys_shown());
        frame.reveal &= keys_shown;
        for action in &mut frame.actions {
            action.focused &= keys_shown;
        }
    }

    pub(crate) fn project(self) -> BackupProjection {
        let Some(id) = self.store.review_id() else {
            return BackupProjection::default();
        };
        let Some(view) = self.store.view() else {
            return BackupProjection::default();
        };

        let mut actions = Vec::new();
        let mut register = |action: Action| {
            actions.push(action);
            u32::try_from(actions.len()).expect("backup action count fits in u32")
        };

        let schedule_id = register(Action::Choose(id, RestoreChoice::Schedule));
        let cancel_id = register(Action::Choose(id, RestoreChoice::Cancel));

        // Never expose raw filesystem paths (POSIX or Windows) to JS: keep only the display basename.
        let safe_name = view.filename.as_deref().and_then(sanitize_backup_filename);

        let (row_title, row_subtitle) = match safe_name {
            Some(name) => (name, tr("Patina backup").to_owned()),
            None => (tr("Patina backup").to_owned(), String::new()),
        };

        let mut frame = BackupFrame {
            open: true,
            reveal: view.reveal,
            scroll_seq: u32::try_from(view.scroll_seq).unwrap_or(u32::MAX),
            scroll_dir: i32::from(view.scroll_dir),
            kicker: tr("Library setup").to_owned(),
            title: tr("Restore a backup").to_owned(),
            subtitle: tr("Review the selected backup before scheduling the restore.").to_owned(),
            warning: tr(
                "When you reopen Patina, this backup replaces any current playlists, settings, favorites, groups, and watch history.",
            )
            .to_owned(),
            rows: vec![BackupRow {
                id: "restore-file".to_owned(),
                title: row_title,
                subtitle: row_subtitle,
                value: String::new(),
                note: String::new(),
                focused: false,
                disabled: false,
                action: 0,
            }],
            actions: vec![
                BackupAction {
                    id: "backup-schedule".to_owned(),
                    title: tr("Schedule restore").to_owned(),
                    primary: true,
                    focused: view.focus == RestoreChoice::Schedule,
                    disabled: false,
                    action: schedule_id,
                },
                BackupAction {
                    id: "backup-cancel".to_owned(),
                    title: tr("Cancel").to_owned(),
                    primary: false,
                    focused: view.focus == RestoreChoice::Cancel,
                    disabled: false,
                    action: cancel_id,
                },
            ],
            text_factor: crate::kit::scale::panel_type(),
            ..BackupFrame::default()
        };

        if let Some(kit) = self.kit {
            kit.with_theme(|theme| {
                frame.panel_bg = format!("#{:06X}", theme.background.panel);
                frame.alt_bg = format!("#{:06X}", theme.background.alt);
                frame.accent_light = format!("#{:06X}", theme.accent.light);
            });
        }

        // Keep the review visible behind its modal while retiring its commands.
        if self.covered.is_some_and(|cover| cover.get()) {
            actions.clear();
            for button in &mut frame.actions {
                button.disabled = true;
            }
        }
        BackupProjection { frame, actions }
    }
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct BackupProjection {
    pub(crate) frame: BackupFrame,
    actions: Vec<Action>,
}

impl BackupProjection {
    pub(crate) fn resolve(&self, index: u32) -> Option<impl FnOnce(Model) -> bool + use<>> {
        let action = *self.actions.get(index.checked_sub(1)? as usize)?;
        Some(move |model: Model| model.apply(action))
    }
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct BackupRow {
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
pub struct BackupAction {
    pub id: String,
    pub title: String,
    pub primary: bool,
    pub focused: bool,
    pub disabled: bool,
    pub action: u32,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct BackupFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub open: bool,
    pub reveal: bool,
    pub scroll_seq: u32,
    pub scroll_dir: i32,
    pub kicker: String,
    pub title: String,
    pub subtitle: String,
    pub warning: String,
    pub panel_bg: String,
    pub alt_bg: String,
    pub accent_light: String,
    pub text_factor: f32,
    pub rows: Vec<BackupRow>,
    pub actions: Vec<BackupAction>,
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::any::Any;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::task::{Context, Waker};

    use nsh_core::element::create_root;
    use nsh_core::prelude::Owner;

    use super::Model;
    use crate::kit::facts::TouchHook;
    use crate::stores::backup::{
        BackupHooks, BackupPort, BackupSession, BackupStore, ExportOutcome, PendingRestoreAction,
        Pickers, SelectedBackup, StageOutcome,
    };
    use crate::stores::ports::{BoxFuture, NoticePort, StoreNotice, TaskPort};

    #[derive(Default)]
    struct TestBackupState {
        selected_name: RefCell<Option<String>>,
        calls: RefCell<Vec<String>>,
    }

    struct TestSession(Rc<TestBackupState>);
    impl BackupSession for TestSession {
        fn save_export(self: Box<Self>) -> BoxFuture<ExportOutcome> {
            Box::pin(async { ExportOutcome::Saved })
        }
        fn cancel_scheduled(self: Box<Self>) -> BoxFuture<bool> {
            Box::pin(async { true })
        }
        fn import_tivimate(self: Box<Self>, _payload: Box<dyn Any>) -> BoxFuture<bool> {
            Box::pin(async { true })
        }
        fn stage_restore(self: Box<Self>, _payload: Box<dyn Any>) -> BoxFuture<StageOutcome> {
            self.0.calls.borrow_mut().push("stage_restore".to_owned());
            Box::pin(async { StageOutcome::Scheduled })
        }
    }

    struct TestBackupPort(Rc<TestBackupState>);
    impl BackupPort for TestBackupPort {
        fn initial_pickers(&self) -> Pickers {
            Pickers::BOTH
        }
        fn has_workers(&self) -> bool {
            true
        }
        fn is_android(&self) -> bool {
            false
        }
        fn restore_is_pending(&self) -> bool {
            false
        }
        fn probe_pickers(&self) {}
        fn begin_backup(&self) -> Option<Box<dyn BackupSession>> {
            Some(Box::new(TestSession(Rc::clone(&self.0))))
        }
        fn flush_favorites(&self) -> BoxFuture<bool> {
            Box::pin(async { true })
        }
        fn confirm_export_dialog(&self) -> BoxFuture<bool> {
            Box::pin(async { true })
        }
        fn pending_restore_dialog(&self, _can_replace: bool) -> BoxFuture<PendingRestoreAction> {
            Box::pin(async { PendingRestoreAction::Keep })
        }
        fn select_import(&self) -> BoxFuture<Option<SelectedBackup>> {
            let selected = self
                .0
                .selected_name
                .borrow()
                .clone()
                .map(|name| SelectedBackup {
                    unnamed_tivimate: false,
                    name: Some(name),
                    payload: Box::new(()),
                });
            Box::pin(async move { selected })
        }
        fn offer_restart(&self) -> BoxFuture<()> {
            Box::pin(async {})
        }
    }

    #[derive(Clone, Default)]
    struct QueueTasks(Rc<RefCell<Vec<BoxFuture<()>>>>);

    impl TaskPort for QueueTasks {
        fn spawn(&self, mut task: BoxFuture<()>) {
            if task
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
            {
                self.0.borrow_mut().push(task);
            }
        }
    }

    impl QueueTasks {
        fn poll_all(&self) {
            let mut remaining = Vec::new();
            for mut task in self.0.borrow_mut().drain(..) {
                if task
                    .as_mut()
                    .poll(&mut Context::from_waker(Waker::noop()))
                    .is_pending()
                {
                    remaining.push(task);
                }
            }
            *self.0.borrow_mut() = remaining;
        }
    }

    struct QuietNotices;
    impl NoticePort for QuietNotices {
        fn notify(&self, _notice: StoreNotice) {}
    }

    pub(crate) struct BackupHarness {
        pub(crate) owner: Owner,
        pub(crate) model: Model,
        state: Rc<TestBackupState>,
        tasks: QueueTasks,
    }

    impl BackupHarness {
        pub(crate) fn open_review(selected_name: Option<&str>) -> Self {
            let state = Rc::new(TestBackupState::default());
            *state.selected_name.borrow_mut() = selected_name.map(str::to_owned);
            let tasks = QueueTasks::default();
            let s_root = Rc::clone(&state);
            let t_root = tasks.clone();
            let (owner, store) = create_root(move || {
                BackupStore::new(
                    TestBackupPort(Rc::clone(&s_root)),
                    t_root,
                    QuietNotices,
                    BackupHooks::default(),
                )
            });
            store.request_restore();
            tasks.poll_all();
            assert!(
                store.review_id().is_some(),
                "request_restore must open a restore-review session"
            );
            Self {
                owner,
                model: Model::mount(store),
                state,
                tasks,
            }
        }

        pub(crate) fn poll(&self) {
            self.tasks.poll_all();
        }

        pub(crate) fn is_open(&self) -> bool {
            self.model.visible()
        }

        pub(crate) fn calls(&self) -> Vec<String> {
            self.state.calls.borrow().clone()
        }

        pub(crate) fn move_focus_left(&self) {
            self.model.store.key(iptv_nav::Action::MoveLeft);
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
