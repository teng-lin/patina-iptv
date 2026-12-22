//! Localized browse copy, placed by the native browser. Controls and their
//! accessibility labels stay on the native nodes.

use std::cell::Cell;

use nsh_core::prelude::*;

use crate::kit::{fonts, scale::Scale, ui_kit};
use crate::theme;

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct VodBrowseText {
    pub text: String,
    pub heading: bool,
    pub font_family: String,
    pub font_size: f32,
    pub color: String,
}

#[derive(Clone, Copy)]
pub(super) enum Part {
    Heading,
    Empty,
}

impl Part {
    fn heading(self) -> bool {
        matches!(self, Self::Heading)
    }

    fn native(self, size: Scale, text: impl Fn() -> SharedString + 'static) -> Text {
        match self {
            Self::Heading => ui_kit::label(size, text)
                .number_of_lines(1)
                .test_id("vod-browse-heading-native"),
            Self::Empty => ui_kit::body(size, text).test_id("vod-browse-empty-native"),
        }
    }

    fn frame(self, size: Scale, text: SharedString) -> VodBrowseText {
        let (font, color) = match self {
            Self::Heading => (fonts::LIST_ITEM, format!("#{:06X}", theme::LIST_TEXT)),
            Self::Empty => (
                fonts::LIST_SECONDARY,
                format!("#FFFFFF{:02X}", theme::TEXT_SECONDARY_ALPHA),
            ),
        };
        VodBrowseText {
            text: text.to_string(),
            heading: self.heading(),
            font_family: fonts::SANS.to_owned(),
            font_size: size.text_px(font).0,
            color,
        }
    }
}

#[derive(Default)]
struct Mounts(Cell<u64>);

#[derive(Clone, Copy, Default)]
pub(super) struct BrowseCopy {
    renderer: Option<Prop<Option<Renderer<VodBrowseText>>>>,
    mount: u64,
}

impl BrowseCopy {
    pub(super) fn new(renderer: Option<Prop<Option<Renderer<VodBrowseText>>>>) -> Self {
        let mount = renderer.map_or(0, |_| {
            global::<Mounts>().with_untracked(|mounts| {
                let next = mounts
                    .0
                    .get()
                    .checked_add(1)
                    .expect("VOD browse mount exhausted");
                mounts.0.set(next);
                next
            })
        });
        Self { renderer, mount }
    }

    pub(super) fn text(
        self,
        part: Part,
        size: Scale,
        text: impl Fn() -> SharedString + Copy + 'static,
    ) -> AnyElement {
        let Some(renderer) = self.renderer else {
            return part.native(size, text).into_element();
        };
        when(
            move || renderer.get().is_some(),
            move || {
                let key: SharedString = format!(
                    "{}:{}",
                    self.mount,
                    if part.heading() { "heading" } else { "empty" }
                )
                .into();
                // The browser's native focus, index, grid and input can update
                // independently. Only changed text or typography reaches JS.
                let frame = computed(move || part.frame(size, text()));
                dynamic(move || Some(renderer.get()?.render(key.clone(), frame.get())))
            },
        )
        .otherwise(move || part.native(size, text))
        .into_element()
    }
}
