//! Display-only channel/program copy shared by the two native preview shells.
//! The shell owns placement, pointer delivery and accessibility visibility.

use crate::kit::fonts::{HEADER_TIMES, MEDIUM, OSD_TEXT, SANS, TITLE};
use crate::kit::scale::Scale;
use crate::theme::BRIGHT_TEXT;
use nsh_core::prelude::*;

#[derive(Clone, Copy)]
pub(crate) enum PreviewKind {
    Swipe,
    List(Scale),
}

/// Already localized and privacy-filtered text. There is no command or content ID.
#[cfg(feature = "mixed-screens")]
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct ChannelPreviewFrame {
    pub channel: String,
    pub title: String,
    pub times: String,
    pub swipe: bool,
    pub channel_size: f32,
    pub title_size: f32,
    pub text_color: String,
    pub secondary_color: String,
    pub font_family: String,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct PreviewBody {
    #[cfg(feature = "mixed-screens")]
    renderer: Option<Prop<Option<Renderer<ChannelPreviewFrame>>>>,
    #[cfg(feature = "mixed-screens")]
    surface: usize,
}

impl PreviewBody {
    #[cfg(feature = "mixed-screens")]
    pub(crate) fn mixed(
        surface: usize,
        renderer: Prop<Option<Renderer<ChannelPreviewFrame>>>,
    ) -> Self {
        Self {
            renderer: Some(renderer),
            surface,
        }
    }

    pub(crate) fn content(
        self,
        kind: PreviewKind,
        labels: impl Fn() -> (String, String, String) + Copy + 'static,
    ) -> AnyElement {
        let native = move || native_copy(kind, labels);
        #[cfg(feature = "mixed-screens")]
        if let Some(renderer) = self.renderer {
            return when(
                move || renderer.get().is_some(),
                move || {
                    let part = match kind {
                        PreviewKind::Swipe => "swipe",
                        PreviewKind::List(_) => "list",
                    };
                    let key = format!("channel-preview:{part}:{}", self.surface);
                    dynamic(move || {
                        let render = renderer.get()?;
                        let (channel, title, times) = labels();
                        let (swipe, channel_size, title_size, text_color, secondary_color) =
                            match kind {
                                PreviewKind::Swipe => (
                                    true,
                                    OSD_TEXT,
                                    OSD_TEXT,
                                    "#ffffff".to_owned(),
                                    "#ffffff".to_owned(),
                                ),
                                PreviewKind::List(size) => (
                                    false,
                                    size.text_px(HEADER_TIMES).0,
                                    size.text_px(TITLE).0,
                                    format!("#{BRIGHT_TEXT:06X}"),
                                    format!("#FFFFFF{:02X}", crate::theme::TEXT_SECONDARY_ALPHA),
                                ),
                            };
                        Some(
                            render
                                .render(
                                    key.clone(),
                                    ChannelPreviewFrame {
                                        channel,
                                        title,
                                        times,
                                        swipe,
                                        channel_size,
                                        title_size,
                                        text_color,
                                        secondary_color,
                                        font_family: SANS.to_owned(),
                                    },
                                )
                                .pointer_events(PointerEvents::None),
                        )
                    })
                },
            )
            .otherwise(native)
            .into_element();
        }
        native().into_element()
    }
}

fn native_copy(
    kind: PreviewKind,
    labels: impl Fn() -> (String, String, String) + Copy + 'static,
) -> View {
    match kind {
        PreviewKind::Swipe => view()
            .gap(px(4.0))
            .child(
                text(move || labels().0)
                    .test_id("swipe-preview-channel")
                    .number_of_lines(1)
                    .text_size(px(OSD_TEXT))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0xFFFFFF)),
            )
            .child(
                text(move || labels().1)
                    .number_of_lines(1)
                    .text_size(px(OSD_TEXT))
                    .text_color(rgb(0xFFFFFF)),
            ),
        PreviewKind::List(size) => view()
            .gap(px(6.0))
            .child(crate::kit::list_rows::small(
                size,
                move || labels().0,
                HEADER_TIMES,
            ))
            .child(
                text(move || labels().1)
                    .font_family(SANS)
                    .font_weight(MEDIUM)
                    .text_size(move || size.text_px(TITLE))
                    .text_color(rgb(BRIGHT_TEXT)),
            )
            .child(
                text(move || labels().2)
                    .font_family(SANS)
                    .text_size(move || size.text_px(HEADER_TIMES))
                    .text_color(rgb(BRIGHT_TEXT)),
            ),
    }
}
