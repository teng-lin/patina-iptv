//! Read-only window facts (`Kit`) and per-view effectful hooks (`TouchHook`).
//!
//! `Kit` is a `Copy` handle holding read-only presentation facts (theme,
//! input mode). Effectful hooks such as `TouchHook` live outside `Kit` and
//! are handed explicitly per view so each view's grants are visible at its
//! call site.

use std::rc::Rc;

use nsh_core::prelude::{Signal, Stored, stored};

use crate::{Input, theme::Theme};

/// Read-only projection of the app-wide theme signal.
#[derive(Clone, Copy)]
pub(crate) struct ThemeFacts {
    theme: Signal<Theme>,
}

impl ThemeFacts {
    pub(crate) fn new(theme: Signal<Theme>) -> Self {
        Self { theme }
    }

    pub(crate) fn with<R>(self, read: impl FnOnce(&Theme) -> R) -> R {
        self.theme.with(read)
    }
}

/// Read-only projection of the app-wide settings revision signal.
#[derive(Clone, Copy)]
pub(crate) struct SettingsFacts {
    revision: Signal<u64>,
}

impl SettingsFacts {
    pub(crate) fn new(revision: Signal<u64>) -> Self {
        Self { revision }
    }

    pub(crate) fn version(self) -> u64 {
        self.revision.get()
    }
}

/// Read-only projection of the app-wide favorites set signal.
#[derive(Clone, Copy)]
pub(crate) struct FavoritesFacts {
    favorites: Signal<std::collections::BTreeSet<usize>>,
}

impl FavoritesFacts {
    pub(crate) fn new(favorites: Signal<std::collections::BTreeSet<usize>>) -> Self {
        Self { favorites }
    }

    pub(crate) fn with<R>(self, read: impl FnOnce(&std::collections::BTreeSet<usize>) -> R) -> R {
        self.favorites.with(read)
    }
}

/// Read-only projection of a window's input mode signal.
#[derive(Clone, Copy)]
pub(crate) struct InputFacts {
    input: Signal<Input>,
}

impl InputFacts {
    pub(crate) fn new(input: Signal<Input>) -> Self {
        Self { input }
    }

    pub(crate) fn get(self) -> Input {
        self.input.get()
    }
}

/// Read-only presentation facts for a window.
#[derive(Clone, Copy)]
pub(crate) struct Kit {
    theme: ThemeFacts,
    input: InputFacts,
}

impl Kit {
    pub(crate) fn new(theme: ThemeFacts, input: InputFacts) -> Self {
        Self { theme, input }
    }

    pub(crate) fn with_theme<R>(self, read: impl FnOnce(&Theme) -> R) -> R {
        self.theme.with(read)
    }

    pub(crate) fn keys_shown(self) -> bool {
        self.input.get().key_hints()
    }

    pub(crate) fn back_controls(self) -> bool {
        let _ = crate::kit::viewport::size();
        let remote_back = matches!(
            nsh_core::prelude::idiom(),
            nsh_core::platform::Idiom::Tv | nsh_core::platform::Idiom::Terminal
        );
        self.input.get().back_controls(remote_back)
    }
}

/// Per-view touch-policy hook handed explicitly by the composition root.
///
/// Calling [`TouchHook::notify`] runs the window's touch/pointer policy
/// (switching input mode, clearing exit deadline, cancelling external
/// hand-off / pending zap) before the view's own press action.
#[derive(Clone, Copy)]
pub(crate) struct TouchHook(Stored<Rc<dyn Fn()>>);

impl TouchHook {
    pub(crate) fn new(hook: impl Fn() + 'static) -> Self {
        Self(stored(Rc::new(hook)))
    }

    pub(crate) fn notify(self) {
        if let Some(hook) = self.0.try_with(|hook| Rc::clone(hook)) {
            hook();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_core::element::create_root;
    use nsh_core::prelude::signal;
    use std::cell::Cell;

    #[test]
    fn kit_reads_theme_and_input_facts_and_touch_hook_runs() {
        let runtime = nsh_core::element::Runtime::default();
        let _entered = runtime.enter();
        let (owner, result) = create_root(|| {
            let theme = signal(Theme::default());
            let input = signal(Input::Keys);
            let kit = Kit::new(ThemeFacts::new(theme), InputFacts::new(input));
            assert!(kit.keys_shown());
            assert_eq!(
                kit.with_theme(|t| t.background.panel),
                Theme::default().background.panel
            );
            input.set(Input::Touch);
            assert!(!kit.keys_shown());

            let hits = Rc::new(Cell::new(0usize));
            let hook = TouchHook::new({
                let hits = Rc::clone(&hits);
                move || hits.set(hits.get() + 1)
            });
            hook.notify();
            hook.notify();
            assert_eq!(hits.get(), 2);
            (hook, hits)
        });
        owner.dispose();
        // Calling TouchHook::notify after owner disposal must be a safe no-op.
        let (hook, hits) = result;
        hook.notify();
        assert_eq!(hits.get(), 2);
    }
}
