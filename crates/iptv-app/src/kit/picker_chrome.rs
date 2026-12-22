//! Shared display facts and native placement for the two picker views.
use nsh_core::prelude::*;

#[derive(Clone, Default, Debug, PartialEq, JsObject)]
pub struct PickerAction {
    pub action: u32,
    pub title: String,
    pub detail: String,
    pub current: bool,
    pub focused: bool,
    pub disabled: bool,
}

#[derive(Clone, Default, Debug, PartialEq, JsObject)]
pub struct PickerChromeFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub open: bool,
    pub scale: f32,
    pub text_scale: f32,
    pub accent: String,
    pub title: String,
    pub info: String,
    pub hint: String,
    pub current_label: String,
    pub actions: Vec<PickerAction>,
}

impl PickerChromeFrame {
    pub(crate) fn paint_key_focus(&mut self, keys_shown: bool) {
        if !keys_shown {
            for action in &mut self.actions {
                action.focused = false;
            }
        }
    }
}

// Identity and query remain private to Rust, even when their display labels
// are identical. Neither arbitrary row indices nor channel ids cross JS.
#[derive(Clone, PartialEq)]
pub(crate) struct Projection {
    pub(crate) identity: u64,
    pub(crate) query: String,
    pub(crate) frame: PickerChromeFrame,
}

impl Projection {
    pub(crate) fn action(&self, action: u32) -> Option<u32> {
        self.frame
            .actions
            .iter()
            .find(|item| item.action == action && !item.disabled)
            .map(|item| item.action)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Renderers {
    pub title: Prop<Option<Renderer<PickerChromeFrame>>>,
    pub actions: Prop<Option<Renderer<PickerChromeFrame>>>,
}

impl Renderers {
    pub(crate) fn present(self) -> bool {
        self.title.get().is_some() && self.actions.get().is_some()
    }

    pub(crate) fn place_title(
        self,
        prefix: &'static str,
        frame: Memo<PickerChromeFrame>,
    ) -> AnyElement {
        let render = self.title;
        let slice = computed(move || {
            frame.with(|f| {
                f.open.then(|| {
                    (
                        f.surface,
                        f.mount,
                        f.scale.to_bits(),
                        f.text_scale.to_bits(),
                        f.title.clone(),
                        f.info.clone(),
                        f.hint.clone(),
                    )
                })
            })
        });
        dynamic(move || {
            let render = render.get()?;
            let (surface, mount) = slice.with(|s| s.as_ref().map(|v| (v.0, v.1)))?;
            let f = frame.get_untracked();
            Some(render.render(format!("{prefix}-title:{surface}:{mount}"), f))
        })
        .into_element()
    }

    pub(crate) fn place_actions(
        self,
        prefix: &'static str,
        frame: Memo<PickerChromeFrame>,
    ) -> AnyElement {
        let render = self.actions;
        let slice = computed(move || {
            frame.with(|f| {
                f.open.then(|| {
                    (
                        f.surface,
                        f.mount,
                        f.version,
                        f.scale.to_bits(),
                        f.text_scale.to_bits(),
                        f.accent.clone(),
                        f.current_label.clone(),
                        f.actions.clone(),
                    )
                })
            })
        });
        dynamic(move || {
            let render = render.get()?;
            let (surface, mount) = slice.with(|s| s.as_ref().map(|v| (v.0, v.1)))?;
            let f = frame.get_untracked();
            Some(render.render(format!("{prefix}-actions:{surface}:{mount}"), f))
        })
        .into_element()
    }
}

// Strict Screens validates both bindings at startup. If either disappears
// later, show the error only while the affected picker is open.
#[cfg(all(patina_embedded_ui, not(test)))]
pub(crate) fn unavailable(open: impl Fn() -> bool + Copy + 'static) -> AnyElement {
    when(open, || {
        view()
            .role(AccessibilityRole::Alert)
            .child(text(crate::kit::i18n::tr(
                "Patina’s interface is incomplete. Reinstall Patina or rebuild its Screens bundle.",
            )))
    })
    .into_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stub_renderer() -> Prop<Option<Renderer<PickerChromeFrame>>> {
        Prop::new(Some(Renderer::new(|_: &PickerChromeFrame| {
            view().into_element()
        })))
    }

    fn absent_renderer() -> Prop<Option<Renderer<PickerChromeFrame>>> {
        Prop::new(None)
    }

    #[test]
    fn both_picker_bindings_are_required() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (owner, ()) = nsh_core::element::create_root(|| {
            let complete = Renderers {
                title: stub_renderer(),
                actions: stub_renderer(),
            };
            assert!(complete.present());

            let missing_title = Renderers {
                title: absent_renderer(),
                actions: stub_renderer(),
            };
            assert!(!missing_title.present());

            let missing_actions = Renderers {
                title: stub_renderer(),
                actions: absent_renderer(),
            };
            assert!(!missing_actions.present());
        });
        owner.dispose();
    }
}
