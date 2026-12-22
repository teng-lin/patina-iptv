//! Feature-local projection and native placement for ordinary picker chrome.
use crate::kit::{
    facts::{Kit, TouchHook},
    i18n::tr,
    picker_chrome::{PickerAction, PickerChromeFrame, Projection, Renderers},
};
use crate::stores::guide_assign::GuideAssignStore;
use iptv_presentation::library::guide_assign::FIXED;
use nsh_core::prelude::*;

#[derive(Clone, Copy)]
pub(crate) struct Model {
    store: GuideAssignStore,
    covered: Memo<bool>,
    kit: Kit,
    scale: Memo<f32>,
    text_scale: Memo<f32>,
}

impl Model {
    pub(crate) fn new(
        store: GuideAssignStore,
        covered: Memo<bool>,
        kit: Kit,
        scale: Memo<f32>,
        text_scale: Memo<f32>,
    ) -> Self {
        Self {
            store,
            covered,
            kit,
            scale,
            text_scale,
        }
    }

    pub(crate) fn apply(self, action: u32) {
        self.store.tap(action as usize);
    }

    pub(crate) fn open(self) -> bool {
        self.store.is_open()
    }

    pub(crate) fn interactive(self) -> bool {
        self.store.is_open() && !self.covered.get()
    }

    pub(crate) fn paint_focus(self, frame: &mut PickerChromeFrame) {
        frame.paint_key_focus(self.kit.keys_shown());
        frame.hint = super::hint(self.store, self.kit).to_owned();
    }

    pub(crate) fn project(self) -> Projection {
        let store = self.store;
        let actions = (1..FIXED.len())
            .map(|index| PickerAction {
                action: index as u32,
                title: super::format_row_title(store.row_fact(index)),
                detail: super::format_row_detail(store.row_fact(index)),
                current: store.row_is_current(index),
                focused: store.focus_index() == Some(index),
                disabled: store.is_busy(),
            })
            .collect();
        Projection {
            identity: store.mixed_identity(),
            query: store.query(),
            frame: PickerChromeFrame {
                open: true,
                scale: self.scale.get(),
                text_scale: self.text_scale.get(),
                accent: self
                    .kit
                    .with_theme(|theme| format!("#{:06X}", theme.accent.light)),
                title: super::title(store),
                info: super::format_now(store.now_fact()),
                current_label: tr("Current").to_owned(),
                actions,
                ..Default::default()
            },
        }
    }
}

pub(crate) fn layer(
    renderers: Option<Renderers>,
    bind: impl Fn(Model) -> Memo<PickerChromeFrame> + Copy + 'static,
    store: GuideAssignStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> AnyElement {
    dynamic(move || {
        let Some(renderers) = renderers.filter(|r| r.present()) else {
            #[cfg(all(patina_embedded_ui, not(test)))]
            return when(
                move || store.is_open(),
                move || crate::kit::missing_renderer(covered),
            )
            .into_element();
            #[cfg(any(test, not(patina_embedded_ui)))]
            return super::layer(store, kit, touch, covered).into_element();
        };
        when(
            move || store.is_open(),
            move || {
                super::panel(store, kit, touch, covered, move |size| {
                    let frame = bind(Model::new(
                        store,
                        computed(covered),
                        kit,
                        computed(move || size.get()),
                        computed(move || size.get() * crate::kit::scale::font_factor()),
                    ));
                    (
                        renderers.place_title("guide-assign", frame),
                        Some(renderers.place_actions("guide-assign", frame)),
                    )
                })
            },
        )
        .into_element()
    })
    .into_element()
}
