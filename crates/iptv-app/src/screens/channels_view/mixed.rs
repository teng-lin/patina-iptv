//! Passive window-local paint. No catalog identities, URLs or input callbacks
//! cross the renderer boundary.
use super::*;
use crate::kit::fonts::{LIST_ITEM, LIST_SECONDARY};

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct ChannelRowFrame {
    pub part: String,
    pub heading: String,
    pub detail: String,
    pub focused: bool,
    pub current: bool,
    pub overlay: bool,
    pub leading: f32,
    pub trailing: f32,
    pub heading_size: f32,
    pub detail_size: f32,
}

#[derive(Clone, Copy)]
pub(super) struct Paint {
    surface: usize,
    renderer: Prop<Option<Renderer<ChannelRowFrame>>>,
    open: Memo<bool>,
    custom_groups: fn(usize) -> bool,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct ChannelRows {
    surface: usize,
    renderer: Option<Prop<Option<Renderer<ChannelRowFrame>>>>,
    custom_groups: Option<fn(usize) -> bool>,
}

impl ChannelRows {
    pub(crate) fn mixed(
        surface: usize,
        renderer: Prop<Option<Renderer<ChannelRowFrame>>>,
        custom_groups: fn(usize) -> bool,
    ) -> Self {
        Self {
            surface,
            renderer: Some(renderer),
            custom_groups: Some(custom_groups),
        }
    }
}

pub(crate) fn mixed_layer(
    store: ChannelsListStore,
    kit: Kit,
    touch: TouchHook,
    body: PreviewBody,
    rows: ChannelRows,
) -> AnyElement {
    let native = move || layer(store, kit, touch, body);
    let Some(renderer) = rows.renderer else {
        return native().into_element();
    };
    when(
        move || renderer.get().is_some(),
        move || {
            list_layer(
                store,
                kit,
                touch,
                body,
                Chrome {
                    size: Scale::new(),
                    paint: Some(Paint {
                        surface: rows.surface,
                        renderer,
                        open: computed(move || store.is_open()),
                        custom_groups: rows.custom_groups.unwrap_or(|_| false),
                    }),
                },
            )
        },
    )
    .otherwise(native)
    .into_element()
}

impl Paint {
    pub(super) fn custom_groups(self) -> bool {
        (self.custom_groups)(self.surface)
    }
    pub(super) fn panel(self, part: &'static str, overlay: impl Fn() -> bool + 'static) -> View {
        let overlay = computed(overlay);
        let key = format!("channel-list:{}:{part}", self.surface);
        view().child(dynamic(move || {
            if !self.open.get() {
                return None;
            }
            let render = self.renderer.get()?;
            let frame = ChannelRowFrame {
                part: part.into(),
                overlay: overlay.get(),
                ..Default::default()
            };
            Some(
                render
                    .render(key.clone(), frame)
                    .absolute()
                    .inset_0()
                    .pointer_events(PointerEvents::None),
            )
        }))
    }

    pub(super) fn heading(
        self,
        part: &'static str,
        size: Scale,
        copy: impl Fn() -> String + 'static,
    ) -> View {
        let copy = computed(copy);
        let key = format!("channel-list:{}:{part}", self.surface);
        view().child(dynamic(move || {
            if !self.open.get() {
                return None;
            }
            let render = self.renderer.get()?;
            let frame = ChannelRowFrame {
                part: part.into(),
                heading: copy.get(),
                heading_size: size.text_px(SECTION).0,
                leading: size.of(if part == "groups" { INSET + 8.0 } else { INSET }),
                ..Default::default()
            };
            Some(
                render
                    .render(key.clone(), frame)
                    .pointer_events(PointerEvents::None),
            )
        }))
    }

    pub(super) fn row(
        self,
        at: Position,
        size: Scale,
        part: &'static str,
        mark: impl Fn() -> Mark + 'static,
        copy: impl Fn() -> (String, String) + 'static,
        space: impl Fn() -> (f32, f32) + 'static,
    ) -> View {
        // Dedupe before allocating the frame. Navigation invalidates the
        // list's focus signal, but only changed rows should enter JS.
        let mark = computed(mark);
        let space = computed(space);
        let pitch = if part == "channel" { ROW_TWO } else { ROW };
        list_rows::row(size, pitch, || Mark::Plain).child(dynamic(move || {
            if !self.open.get() {
                return None;
            }
            let render = self.renderer.get()?;
            let (heading, detail) = copy();
            let (left, right) = space.get();
            let mark = mark.get();
            let frame = ChannelRowFrame {
                part: part.into(),
                heading,
                detail,
                focused: mark == Mark::Focused,
                current: mark == Mark::Current,
                leading: size.of(INSET) + left,
                trailing: size.of(INSET) + right,
                heading_size: size.text_px(LIST_ITEM).0,
                detail_size: size.text_px(LIST_SECONDARY).0,
                ..Default::default()
            };
            let key = format!("channel-list:{}:{part}:{}", self.surface, at.index());
            Some(
                render
                    .render(key, frame)
                    .absolute()
                    .inset_0()
                    .pointer_events(PointerEvents::None),
            )
        }))
    }
}
