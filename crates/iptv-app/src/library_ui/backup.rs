//! Setup confirmation page before the runtime stages a chosen backup.
//!
//! Pure view over [`BackupStore`] — holds no `Ui`, no runtime/settings
//! references, no `WindowSet`, and no sibling feature imports.

#[cfg(any(test, not(patina_embedded_ui)))]
use std::cell::Cell;

use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::stores::backup::BackupStore;
#[cfg(any(test, not(patina_embedded_ui)))]
use crate::{
    kit::{
        fonts::MEDIUM,
        i18n::tr,
        scale::Scale,
        setup_view,
        ui_kit::{
            self, FocusScroll,
            icons::{self, Icon},
        },
    },
    stores::backup::RestoreChoice,
    theme::{LIST_TEXT, RADIUS},
};

#[cfg(feature = "mixed-screens")]
pub(crate) mod model;

#[cfg(any(test, not(patina_embedded_ui)))]
pub(crate) fn layer(
    store: BackupStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    let review = computed(move || store.review_id());
    dynamic(move || match review.get() {
        Some(id) => untracked(move || screen(store, id, kit, touch, covered)),
        None => view(),
    })
}

#[cfg(feature = "mixed-screens")]
pub(crate) type BackupRenderer = Prop<Option<Renderer<model::BackupFrame>>>;

#[cfg(feature = "mixed-screens")]
pub(crate) fn mixed_layer(
    render: Option<BackupRenderer>,
    bind: impl Fn(model::Model) -> Memo<model::BackupFrame> + Copy + 'static,
    covered: impl Fn() -> bool + Copy + 'static,
    store: BackupStore,
    kit: Kit,
    touch: TouchHook,
) -> impl IntoElement {
    #[cfg(all(patina_embedded_ui, not(test)))]
    let fallback = {
        // The mixed binding already carries the touch hook on every surface.
        let _ = touch;
        move || {
            when(
                move || store.review_id().is_some(),
                move || crate::kit::missing_renderer(covered),
            )
            .into_element()
        }
    };
    #[cfg(any(test, not(patina_embedded_ui)))]
    let fallback = move || layer(store, kit, touch, covered).into_element();

    let Some(render) = render else {
        return fallback();
    };
    when(
        move || render.get().is_some() && store.review_id().is_some(),
        move || {
            let frame = bind(model::Model::mount(store).with_kit(kit).with_cover(covered));
            view()
                .absolute()
                .inset_0()
                .accessibility_elements_hidden(covered)
                .child(dynamic(move || {
                    let render = render.get()?;
                    let frame = frame.get();
                    frame.open.then(|| {
                        let key = format!("{}:{}", frame.surface, frame.mount);
                        render.render(key, frame).absolute().inset_0()
                    })
                }))
        },
    )
    .otherwise(fallback)
    .into_element()
}

#[cfg(any(test, not(patina_embedded_ui)))]
fn screen(
    store: BackupStore,
    id: u64,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> View {
    let size = Scale::new();
    let scrolling = FocusScroll::new();
    let last_scroll = Cell::new(0u64);
    effect(move || {
        if let Some(v) = store.view()
            && v.scroll_seq != last_scroll.get()
        {
            last_scroll.set(v.scroll_seq);
            scrolling.scroll_by(f32::from(v.scroll_dir) * size.of(96.0));
        }
    });
    let schedule_focused = move || {
        store
            .view()
            .is_some_and(|v| v.focus == RestoreChoice::Schedule)
    };
    let cancel = move || {
        store
            .view()
            .is_some_and(|v| v.focus == RestoreChoice::Cancel)
    };
    let reveal = move || kit.keys_shown() && store.view().is_some_and(|v| v.reveal);
    let intro = setup_view::intro(
        size,
        move || tr("Restore a backup"),
        move || tr("Review the selected backup before scheduling the restore."),
    );
    let content = view()
        .gap(move || size.px(14.0))
        .child(archive(store, kit, size))
        .child(
            ui_kit::body(size, move || {
                tr("When you reopen Patina, this backup replaces any current playlists, settings, favorites, groups, and watch history.")
            })
            .test_id("restore-warning")
            .text_color(rgb(LIST_TEXT)),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap(move || size.px(12.0))
                .child(scrolling.control(
                    setup_view::primary_kit(
                        kit,
                        touch,
                        size,
                        move || tr("Schedule restore"),
                        schedule_focused,
                        move || {
                            store.choose(id, RestoreChoice::Schedule);
                        },
                    ),
                    move || reveal() && schedule_focused(),
                ))
                .child(scrolling.control(
                    ui_kit::button_kit(kit, touch, size, move || tr("Cancel"), cancel, move || {
                        store.choose(id, RestoreChoice::Cancel);
                    }),
                    move || reveal() && cancel(),
                )),
        );
    setup_view::frame_kit(
        kit,
        size,
        move || tr("Library setup"),
        scrolling,
        setup_view::columns(size, intro, content),
    )
    .test_id("restore-review")
    .accessibility_elements_hidden(covered)
}

#[cfg(any(test, not(patina_embedded_ui)))]
fn archive(store: BackupStore, kit: Kit, size: Scale) -> View {
    let filename = move || store.view().and_then(|v| v.filename);
    let shown = move || filename().unwrap_or_else(|| tr("Patina backup").to_owned());
    view()
        .test_id("restore-file")
        .rounded(px(RADIUS))
        .p(move || size.px(14.0))
        .flex_row()
        .items_center()
        .gap(move || size.px(14.0))
        .bg(move || rgb(kit.with_theme(|theme| theme.background.alt)))
        .child(
            svg(icons::src(Icon::Archive))
                .size(move || size.px(20.0))
                .flex_shrink_0()
                .text_color(move || rgb(kit.with_theme(|theme| theme.accent.light)))
                .accessibility_elements_hidden(true),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .gap(move || size.px(4.0))
                .child(
                    ui_kit::body(size, shown)
                        .font_weight(MEDIUM)
                        .text_color(rgb(LIST_TEXT)),
                )
                .child(when(
                    move || filename().is_some(),
                    move || ui_kit::caption(size, move || tr("Patina backup")),
                )),
        )
}
