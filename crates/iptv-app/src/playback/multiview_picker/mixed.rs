//! Feature-local projection and native placement for ordinary picker chrome.
use crate::kit::{
    facts::{Kit, TouchHook},
    i18n::tr,
    picker_chrome::{PickerAction, PickerChromeFrame, Projection, Slots},
};
use crate::stores::multiview::{MultiviewStore, PickerCommand};
use iptv_presentation::channel_picker::Pane;
use nsh_core::prelude::*;

#[derive(Clone, Copy)]
pub(crate) struct Model {
    store: MultiviewStore,
    covered: Memo<bool>,
    kit: Kit,
    scale: Memo<f32>,
    text_scale: Memo<f32>,
}

impl Model {
    pub(crate) fn new(
        store: MultiviewStore,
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
        match action {
            0 => (self.store.hooks().picker_type_query)(""),
            1 => self.store.picker_command(PickerCommand::Close),
            _ => unreachable!("only projected picker actions can dispatch"),
        }
    }

    pub(crate) fn open(self) -> bool {
        self.store.picker_is_open()
    }

    pub(crate) fn interactive(self) -> bool {
        self.store.picker_is_open() && !self.covered.get()
    }

    pub(crate) fn paint_focus(self, frame: &mut PickerChromeFrame) {
        frame.paint_key_focus(self.kit.keys_shown());
    }

    pub(crate) fn project(self) -> Projection {
        let store = self.store;
        let (identity, pane, query) = store
            .read_picker(|picker| {
                (
                    picker.generation,
                    picker.state.pane,
                    picker.state.query().to_owned(),
                )
            })
            .expect("visible picker");
        let actions = [(0, tr("Clear"), Pane::Clear), (1, tr("Close"), Pane::Close)]
            .into_iter()
            .map(|(action, title, target)| PickerAction {
                action,
                title: title.to_owned(),
                focused: pane == target,
                ..Default::default()
            })
            .collect();
        Projection {
            identity,
            query,
            frame: PickerChromeFrame {
                open: true,
                scale: self.scale.get(),
                text_scale: self.text_scale.get(),
                title: super::title_text(store).to_owned(),
                actions,
                ..Default::default()
            },
        }
    }
}

pub(crate) fn layer(
    slots: Option<Slots>,
    bind: impl Fn(Model) + Copy + 'static,
    store: MultiviewStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> AnyElement {
    let Some(slots) = slots else {
        return super::layer(store, kit, touch, covered).into_element();
    };
    dynamic(move || {
        if !slots.present() {
            return super::layer(store, kit, touch, covered).into_element();
        }
        when(
            move || store.picker_is_open(),
            move || {
                super::screen(store, kit, touch, covered, move |size| {
                    bind(Model::new(
                        store,
                        computed(covered),
                        kit,
                        computed(move || size.get()),
                        computed(move || size.get() * crate::kit::scale::font_factor()),
                    ));
                    (
                        slots.title.place(|s| s).into_element(),
                        vec![slots.actions.place(|s| s).into_element()],
                    )
                })
            },
        )
        .into_element()
    })
    .into_element()
}
