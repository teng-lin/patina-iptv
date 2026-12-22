//! Presentation shared by the native and opt-in TSX confirmation bodies.

use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::{fonts, scale::Scale, ui_kit};
use crate::stores::chrome::ChromeStore;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Quit,
    Recovery,
}

impl Kind {
    pub(crate) fn title_size(self) -> f32 {
        match self {
            Self::Quit => fonts::TITLE,
            Self::Recovery => fonts::LIST_SECONDARY,
        }
    }

    pub(crate) fn title_ink(self) -> u32 {
        match self {
            Self::Quit => crate::theme::LIST_TEXT,
            Self::Recovery => crate::theme::BRIGHT_TEXT,
        }
    }

    pub(crate) fn gap(self) -> f32 {
        match self {
            Self::Quit => 8.0,
            Self::Recovery => 12.0,
        }
    }

    pub(crate) fn action_gap(self) -> f32 {
        match self {
            Self::Quit => 12.0,
            Self::Recovery => 8.0,
        }
    }

    pub(crate) fn action_top(self) -> f32 {
        match self {
            Self::Quit => 8.0,
            Self::Recovery => 0.0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Choice<A> {
    pub(crate) action: A,
    pub(crate) id: &'static str,
    pub(crate) label: &'static str,
    pub(crate) primary: bool,
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, PartialEq, Eq)]
pub(super) struct ResetContext {
    pub(super) failure: super::startup_view::FailureId,
    pub(super) actions: &'static [iptv_presentation::library_recovery::Action],
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Prompt<A> {
    pub(crate) title: &'static str,
    pub(crate) body: &'static str,
    pub(crate) choices: [Choice<A>; 2],
    pub(crate) focused: Option<A>,
    pub(crate) disabled: bool,
    #[cfg(feature = "mixed-screens")]
    pub(super) reset_context: Option<ResetContext>,
}

#[derive(Clone, Copy)]
pub(crate) struct Confirmation<A> {
    pub(crate) kind: Kind,
    pub(crate) read: fn(ChromeStore) -> Prompt<A>,
    pub(crate) choose: fn(ChromeStore, A),
}

#[derive(Clone, Copy)]
pub(crate) struct MountedConfirmation<A> {
    confirmation: Confirmation<A>,
    chrome: ChromeStore,
}

impl<A: Copy + Eq> MountedConfirmation<A> {
    #[cfg(feature = "mixed-screens")]
    pub(crate) fn kind(self) -> Kind {
        self.confirmation.kind
    }

    pub(crate) fn prompt(self) -> Prompt<A> {
        (self.confirmation.read)(self.chrome)
    }

    pub(crate) fn choose(self, action: A) {
        let current = untracked(|| self.prompt());
        if current.focused.is_some() && !current.disabled {
            (self.confirmation.choose)(self.chrome, action);
        }
    }
}

impl<A: Copy + Eq + 'static> Confirmation<A> {
    pub(super) fn mount(self, chrome: ChromeStore) -> MountedConfirmation<A> {
        MountedConfirmation {
            confirmation: self,
            chrome,
        }
    }

    pub(crate) fn body(
        self,
        chrome: ChromeStore,
        kit: Kit,
        touch: TouchHook,
        size: Scale,
    ) -> AnyElement {
        let kind = self.kind;
        let mounted = self.mount(chrome);
        #[cfg(feature = "mixed-screens")]
        if let Some(slot) = crate::mixed::confirmation_slot(kind) {
            crate::mixed::bind_confirmation(mounted, kit, touch, size);
            return slot.place(|view| view);
        }

        let prompt = computed(move || mounted.prompt());
        let mut title = text(move || prompt.get().title)
            .font_family(fonts::SANS)
            .text_size(move || size.text_px(kind.title_size()))
            .text_color(rgb(kind.title_ink()));
        title = match kind {
            Kind::Quit => title.number_of_lines(1),
            Kind::Recovery => title.font_weight(fonts::MEDIUM),
        };
        let mut buttons = view()
            .flex_row()
            .flex_wrap()
            .gap(move || size.px(kind.action_gap()))
            .pt(move || size.px(kind.action_top()));

        for (index, choice) in prompt.get_untracked().choices.into_iter().enumerate() {
            let label = move || prompt.get().choices[index].label;
            let focused = move || prompt.get().focused == Some(choice.action) && kit.keys_shown();
            let press = move || mounted.choose(choice.action);
            let button = if choice.primary {
                ui_kit::primary_button_kit(kit, touch, size, label, focused, press)
            } else {
                ui_kit::button_kit(kit, touch, size, label, focused, press)
            };
            let button =
                button
                    .test_id(choice.id)
                    .accessibility_state(move || AccessibilityState {
                        disabled: prompt.get().disabled,
                        ..Default::default()
                    });
            buttons = buttons.child(match kind {
                Kind::Quit => button,
                Kind::Recovery => chrome.store_failure_scroll().control(button, focused),
            });
        }

        view()
            .gap(move || size.px(kind.gap()))
            .child(title)
            .child(ui_kit::body(size, move || prompt.get().body))
            .child(buttons)
            .into_element()
    }
}
