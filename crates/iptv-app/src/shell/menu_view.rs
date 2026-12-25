//! Pure view for the guide's context menus as scrolling side panels, and
//! the program description popover (`MenuStore`).

use iptv_presentation::menu::{MenuItem, SportsItem};
use nsh_core::Checked;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
#[cfg(feature = "mixed-screens")]
use crate::kit::fonts::CAPTION;
use crate::kit::fonts::{
    HEADER_BODY, HEADER_TIMES, LIST_ITEM, MEDIUM, SANS, SECTION, TITLE, text_size_to_fit,
    text_width,
};
use crate::kit::i18n::tr;
use crate::kit::list_rows::{self, Mark, ROW};
use crate::kit::presentation::{DisplayRow, Finish, finish, paint};
use crate::kit::scale::{Scale, tv_hint_size};
use crate::kit::ui_kit;
use crate::stores::menu::{MenuActivation, MenuPanelView, MenuStore};
use crate::theme::{FOCUSED_CELL, LIST_TEXT, RADIUS, RADIUS_LARGE};
use crate::tint;
use iptv_presentation::sports::PanelTag;

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy)]
pub(crate) struct MenuRenderers {
    pub(crate) menu: Prop<Option<Renderer<MenuFrame>>>,
    pub(crate) playlist_menu: Prop<Option<Renderer<MenuFrame>>>,
    pub(crate) description: Prop<Option<Renderer<DescriptionFrame>>>,
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct MenuRowFrame {
    pub well: String,
    pub evidence: String,
    pub tentative: bool,
    pub action: u32,
    pub has_action: bool,
    pub has_context: bool,
    pub is_heading: bool,
    pub info: bool,
    pub enabled: bool,
    pub focused: bool,
    pub has_checkbox: bool,
    pub checked: bool,
    pub wraps: bool,
    pub title: String,
    pub subtitle: String,
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct MenuFrame {
    pub game: bool,
    pub league: String,
    pub game_state: String,
    pub score: String,
    pub back_label: String,
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub open: bool,
    pub playlist: bool,
    /// The panel behind it is clear: the layout draws the whole menu. Action 0
    /// then goes back, as it does on a game's sheet.
    pub plain: bool,
    pub fixed_heading: String,
    pub rows: Vec<MenuRowFrame>,
    pub scale: f32,
    pub title_text_size: f32,
    pub section_text_size: f32,
    pub item_text_size: f32,
    pub caption_text_size: f32,
    pub alt_bg: String,
    pub accent: String,
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct DescriptionFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub open: bool,
    pub title: String,
    pub subtitle: String,
    pub body: String,
    pub can_record: bool,
    pub record_label: String,
    pub scale: f32,
    pub title_text_size: f32,
    pub subtitle_text_size: f32,
    pub body_text_size: f32,
    pub button_text_size: f32,
    pub panel_bg: String,
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MenuProjection {
    // A change of subject or playback context invalidates even identical actions.
    sports: Option<(iptv_presentation::sports::Panel, bool)>,
    identity: Option<(
        iptv_presentation::menu::Target,
        iptv_presentation::lists::ListId,
        Option<i32>,
        bool,
    )>,
    actions: Vec<Option<(MenuItem, bool)>>,
    pub(crate) frame: MenuFrame,
}

#[cfg(feature = "mixed-screens")]
impl MenuProjection {
    pub(crate) fn permits_back(&self) -> bool {
        self.frame.game || self.frame.plain
    }
    pub(crate) fn resolve(&self, action: u32, context: bool) -> Option<(MenuItem, bool)> {
        let index = action.checked_sub(1)? as usize;
        let (item, has_context) = (*self.actions.get(index)?)?;
        if context && !has_context {
            return None;
        }
        Some((item, context))
    }
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DescriptionProjection {
    origin: Option<iptv_presentation::menu::Origin>,
    pub(crate) frame: DescriptionFrame,
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MenuLayout {
    pub(crate) scale: f32,
    pub(crate) title_text_size: f32,
    pub(crate) section_text_size: f32,
    pub(crate) item_text_size: f32,
    pub(crate) caption_text_size: f32,
    pub(crate) subtitle_text_size: f32,
    pub(crate) body_text_size: f32,
    pub(crate) button_text_size: f32,
    pub(crate) alt_bg: String,
    pub(crate) panel_bg: String,
    pub(crate) accent: String,
}

#[cfg(feature = "mixed-screens")]
impl MenuLayout {
    fn from_kit(kit: Kit, size: Scale) -> Self {
        Self {
            scale: size.of(1.0),
            title_text_size: size.text_px(TITLE).0,
            section_text_size: size.text_px(SECTION).0,
            item_text_size: size.text_px(LIST_ITEM).0,
            caption_text_size: size.text_px(CAPTION).0,
            subtitle_text_size: size.text_px(HEADER_TIMES).0,
            body_text_size: size.text_px(HEADER_BODY).0,
            button_text_size: size.text_px(HEADER_BODY).0,
            alt_bg: format!("#{:06X}", kit.with_theme(|t| t.background.alt)),
            panel_bg: format!("#{:06X}", kit.with_theme(|t| t.background.panel)),
            accent: format!("#{:06X}", kit.with_theme(|t| t.accent.main)),
        }
    }
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy)]
pub(crate) struct MenuPanelModel<const PLAYLIST: bool> {
    store: MenuStore,
    kit: Kit,
    hidden: Memo<bool>,
    layout: Memo<MenuLayout>,
}

#[cfg(feature = "mixed-screens")]
impl<const PLAYLIST: bool> MenuPanelModel<PLAYLIST> {
    pub(crate) fn new(
        store: MenuStore,
        kit: Kit,
        hidden: Memo<bool>,
        layout: Memo<MenuLayout>,
    ) -> Self {
        Self {
            store,
            kit,
            hidden,
            layout,
        }
    }

    pub(crate) fn visible(self) -> bool {
        !self.hidden.get()
            && self.store.is_menu_open()
            && (!self.store.panel_view().sports_panel || renders_sports_menu(self.store))
            && (self.store.is_playlist_popup_open() == PLAYLIST)
    }

    pub(crate) fn paint_focus(self, frame: &mut MenuFrame) {
        if !self.kit.keys_shown() {
            for row in &mut frame.rows {
                row.focused = false;
            }
        }
    }

    pub(crate) fn project(self) -> MenuProjection {
        let panel = self.store.panel_view();
        let identity = panel.ordinary_identity;
        let sports = self.store.sports_panel();
        let game = game_sheet(self.store).is_some();
        let native_heading = sports.is_some() && !game;
        let plain = sports.is_none() && crate::mixed::own_menu();
        let mut actions = Vec::with_capacity(panel.rows.len());
        let mut rows = Vec::with_capacity(panel.rows.len());
        for (index, row) in panel.rows.iter().enumerate() {
            let has_context = row.tag == Some(PanelTag::Confirmed);
            actions.push(row.item.map(|item| (item, has_context)));
            rows.push(MenuRowFrame {
                well: row.well.clone().unwrap_or_default(),
                evidence: row.tag.map(tag_text).unwrap_or_default().to_owned(),
                tentative: row.tag == Some(PanelTag::NotVerified),
                action: if row.item.is_some() {
                    (index + 1) as u32
                } else {
                    0
                },
                has_action: row.item.is_some(),
                has_context,
                is_heading: row.is_heading,
                info: row.info,
                enabled: row.enabled,
                focused: panel.focus == Some(index),
                has_checkbox: row.playlist_checked.is_some(),
                checked: row.playlist_checked == Some(true),
                wraps: row.wraps,
                title: row.title.clone(),
                subtitle: row.subtitle.clone(),
            });
        }
        let layout = self.layout.get();
        MenuProjection {
            sports,
            identity,
            actions,
            frame: MenuFrame {
                game,
                league: panel.kicker.unwrap_or_default(),
                game_state: panel.state.unwrap_or_default(),
                score: panel.score.unwrap_or_default(),
                back_label: tr("Back").to_owned(),
                open: panel.open,
                playlist: PLAYLIST,
                plain,
                fixed_heading: if native_heading {
                    String::new()
                } else {
                    panel.fixed_heading.unwrap_or_default()
                },
                rows,
                scale: layout.scale,
                title_text_size: layout.title_text_size,
                section_text_size: layout.section_text_size,
                item_text_size: layout.item_text_size,
                caption_text_size: layout.caption_text_size,
                alt_bg: layout.alt_bg,
                accent: layout.accent,
                ..MenuFrame::default()
            },
        }
    }

    pub(crate) fn back(self) {
        self.store.back();
    }
    pub(crate) fn perform(self, item: MenuItem, context: bool) {
        self.store.perform(
            item,
            if context {
                MenuActivation::CONTEXT
            } else {
                MenuActivation::SELECT
            },
        );
    }
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy)]
pub(crate) struct DescriptionModel {
    store: MenuStore,
    hidden: Memo<bool>,
    layout: Memo<MenuLayout>,
}

#[cfg(feature = "mixed-screens")]
impl DescriptionModel {
    pub(crate) fn new(store: MenuStore, hidden: Memo<bool>, layout: Memo<MenuLayout>) -> Self {
        Self {
            store,
            hidden,
            layout,
        }
    }

    pub(crate) fn visible(self) -> bool {
        !self.hidden.get() && self.store.is_description_open()
    }

    pub(crate) fn project(self) -> DescriptionProjection {
        let desc = self.store.description_view();
        let origin = desc.as_ref().map(|d| d.origin);
        let layout = self.layout.get();
        let frame = match desc {
            Some(desc) => DescriptionFrame {
                open: true,
                title: desc.title,
                subtitle: desc.subtitle,
                body: desc.body,
                can_record: desc.can_record,
                record_label: tr("Record").to_owned(),
                scale: layout.scale,
                title_text_size: layout.title_text_size,
                subtitle_text_size: layout.subtitle_text_size,
                body_text_size: layout.body_text_size,
                button_text_size: layout.button_text_size,
                panel_bg: layout.panel_bg,
                ..DescriptionFrame::default()
            },
            None => DescriptionFrame::default(),
        };
        DescriptionProjection { origin, frame }
    }

    pub(crate) fn record(self) {
        self.store.record_description();
    }
}

#[cfg(feature = "mixed-screens")]
type MixedDescriptionHooks = (
    usize,
    Prop<Option<Renderer<DescriptionFrame>>>,
    fn(usize, DescriptionModel, TouchHook) -> Memo<DescriptionFrame>,
);

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy)]
struct MixedMenuHooks<const PLAYLIST: bool> {
    menu_renderer: Prop<Option<Renderer<MenuFrame>>>,
    description_renderer: Prop<Option<Renderer<DescriptionFrame>>>,
    bind_menu: fn(usize, MenuPanelModel<PLAYLIST>, TouchHook) -> Memo<MenuFrame>,
    bind_description: fn(usize, DescriptionModel, TouchHook) -> Memo<DescriptionFrame>,
    surface: usize,
}

/// Main context menu and program description layer (when not showing the
/// playlist visibility popup).
pub(crate) fn layer(
    store: MenuStore,
    kit: Kit,
    touch: TouchHook,
    menu_hidden: impl Fn() -> bool + Copy + 'static,
    layer_covered: impl Fn() -> bool + Copy + 'static,
    description_hidden: impl Fn() -> bool + Copy + 'static,
    description_bottom: impl Fn() -> f32 + Copy + 'static,
) -> impl IntoElement {
    when(
        move || !store.is_playlist_popup_open(),
        move || {
            menu_layer::<false>(
                store,
                kit,
                touch,
                menu_hidden,
                layer_covered,
                description_hidden,
                description_bottom,
                #[cfg(feature = "mixed-screens")]
                None,
            )
        },
    )
}

#[cfg(feature = "mixed-screens")]
#[allow(clippy::too_many_arguments)]
pub(crate) fn mixed_layer(
    surface: usize,
    renderers: Option<MenuRenderers>,
    bind_menu: fn(usize, MenuPanelModel<false>, TouchHook) -> Memo<MenuFrame>,
    bind_description: fn(usize, DescriptionModel, TouchHook) -> Memo<DescriptionFrame>,
    store: MenuStore,
    kit: Kit,
    touch: TouchHook,
    menu_hidden: impl Fn() -> bool + Copy + 'static,
    layer_covered: impl Fn() -> bool + Copy + 'static,
    description_hidden: impl Fn() -> bool + Copy + 'static,
    description_bottom: impl Fn() -> f32 + Copy + 'static,
) -> impl IntoElement {
    let Some(renderers) = renderers else {
        return layer(
            store,
            kit,
            touch,
            menu_hidden,
            layer_covered,
            description_hidden,
            description_bottom,
        )
        .into_element();
    };
    let hooks = Some(MixedMenuHooks {
        menu_renderer: renderers.menu,
        description_renderer: renderers.description,
        bind_menu,
        bind_description,
        surface,
    });
    when(
        move || !store.is_playlist_popup_open(),
        move || {
            menu_layer::<false>(
                store,
                kit,
                touch,
                menu_hidden,
                layer_covered,
                description_hidden,
                description_bottom,
                hooks,
            )
        },
    )
    .into_element()
}

/// Playlist visibility popup layer (mounted above the guide sidebar).
pub(crate) fn playlist_layer(
    store: MenuStore,
    kit: Kit,
    touch: TouchHook,
    menu_hidden: impl Fn() -> bool + Copy + 'static,
    layer_covered: impl Fn() -> bool + Copy + 'static,
    description_hidden: impl Fn() -> bool + Copy + 'static,
    description_bottom: impl Fn() -> f32 + Copy + 'static,
) -> impl IntoElement {
    when(
        move || store.is_playlist_popup_open(),
        move || {
            menu_layer::<true>(
                store,
                kit,
                touch,
                menu_hidden,
                layer_covered,
                description_hidden,
                description_bottom,
                #[cfg(feature = "mixed-screens")]
                None,
            )
        },
    )
}

#[cfg(feature = "mixed-screens")]
#[allow(clippy::too_many_arguments)]
pub(crate) fn mixed_playlist_layer(
    surface: usize,
    renderers: Option<MenuRenderers>,
    bind_menu: fn(usize, MenuPanelModel<true>, TouchHook) -> Memo<MenuFrame>,
    bind_description: fn(usize, DescriptionModel, TouchHook) -> Memo<DescriptionFrame>,
    store: MenuStore,
    kit: Kit,
    touch: TouchHook,
    menu_hidden: impl Fn() -> bool + Copy + 'static,
    layer_covered: impl Fn() -> bool + Copy + 'static,
    description_hidden: impl Fn() -> bool + Copy + 'static,
    description_bottom: impl Fn() -> f32 + Copy + 'static,
) -> impl IntoElement {
    let Some(renderers) = renderers else {
        return playlist_layer(
            store,
            kit,
            touch,
            menu_hidden,
            layer_covered,
            description_hidden,
            description_bottom,
        )
        .into_element();
    };
    let hooks = Some(MixedMenuHooks {
        menu_renderer: renderers.playlist_menu,
        description_renderer: renderers.description,
        bind_menu,
        bind_description,
        surface,
    });
    when(
        move || store.is_playlist_popup_open(),
        move || {
            menu_layer::<true>(
                store,
                kit,
                touch,
                menu_hidden,
                layer_covered,
                description_hidden,
                description_bottom,
                hooks,
            )
        },
    )
    .into_element()
}

/// Width shared by the side panel and notices beside it.
fn game_sheet(store: MenuStore) -> Option<iptv_presentation::sports::Panel> {
    if !crate::kit::layout::sports_custom() {
        return None;
    }
    match store.sports_panel()? {
        (
            panel @ (iptv_presentation::sports::Panel::Game { .. }
            | iptv_presentation::sports::Panel::CandidatesExhausted(_)),
            _,
        ) => Some(panel),
        _ => None,
    }
}

// Only bounded option menus with public action text fit MenuBody. Feed lists
// contain source labels, Hidden can be unbounded and Absence can include a
// channel. Keep those in the virtual list with native accessibility and input.
#[cfg(feature = "mixed-screens")]
fn renders_sports_menu(store: MenuStore) -> bool {
    use iptv_presentation::sports::Panel;
    matches!(
        store.sports_panel(),
        Some((
            Panel::Team { .. } | Panel::Group(_) | Panel::Unfollow(_) | Panel::ChannelAnswer { .. },
            _
        ))
    ) || game_sheet(store).is_some()
}

pub(super) fn panel_width(size: Scale) -> f32 {
    size.whole(list_rows::CONTEXT_MENU_WIDTH)
        .min(crate::kit::viewport::size().width.0)
}

#[derive(Clone, Copy)]
struct NativeMenuStyle {
    size: Scale,
    surface: Finish,
    sports: Memo<bool>,
}

impl NativeMenuStyle {
    fn colors(self) -> Finish {
        if self.sports.get() {
            self.surface
        } else {
            Finish::default()
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn menu_layer<const PLAYLIST: bool>(
    store: MenuStore,
    kit: Kit,
    touch: TouchHook,
    menu_hidden: impl Fn() -> bool + Copy + 'static,
    layer_covered: impl Fn() -> bool + Copy + 'static,
    description_hidden: impl Fn() -> bool + Copy + 'static,
    description_bottom: impl Fn() -> f32 + Copy + 'static,
    #[cfg(feature = "mixed-screens")] mixed: Option<MixedMenuHooks<PLAYLIST>>,
) -> impl IntoElement {
    let panel = computed(move || store.panel_view());
    // Both the sheet surround and native lists belong to the Sports panel.
    // Follow the actual menu target across nested panels and back to ordinary menus.
    let size = Scale::new();
    let style = NativeMenuStyle {
        size,
        surface: finish(),
        sports: computed(move || store.sports_panel().is_some()),
    };
    let open = move || panel.with(|p| p.open);
    let fixed_heading = move || panel.with(|p| p.fixed_heading.clone());
    let count = move || panel.with(|p| p.rows.len());
    let list = element_ref();
    let focus = computed(move || panel.with(|p| p.focus));
    let channel_page = computed(move || panel.with(|p| p.channel_page));
    let last_channel_page = std::cell::Cell::new(0);
    let page_focus = signal(None::<MenuItem>);
    effect(move || {
        let page = channel_page.get();
        let page_changed = last_channel_page.replace(page) != page;
        let transfer = page_changed && open() && screen_reader();
        if !open() {
            page_focus.set(None);
        }
        if let Some(i) = focus.get()
            && (kit.keys_shown() || page_changed)
        {
            if transfer {
                page_focus.set(panel.with(|p| p.rows.get(i).and_then(|row| row.item)));
            }
            list.scroll_to_index(i as u32, percentage(0.5), px(0.0), false);
        }
    });
    let layer_open = move || open() || store.is_description_open();
    let menu_opacity = move || if open() { 1.0_f32 } else { 0.0 };
    let native_body = move || {
        view()
            .flex_1()
            .min_h(px(0.0))
            .child(when(
                move || fixed_heading().is_some(),
                move || heading_band(store, kit, touch, style, panel),
            ))
            .child(
                view()
                    .test_id("menu-scroll-viewport")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_hidden()
                    .child(
                        nsh_core::element::list(count, move |at| {
                            // A recycled cell's position can change before the
                            // host delivers a press for the row it displayed.
                            let action = computed(move || {
                                panel.with(|p| {
                                    p.rows
                                        .get(at.index())
                                        .map(|row| (row.item, row.tag == Some(PanelTag::Confirmed)))
                                })
                            });
                            let row_ref = element_ref();
                            effect(move || {
                                if let Some(item) = action.get().and_then(|action| action.0)
                                    && page_focus.get() == Some(item)
                                {
                                    drop(request_animation_frame(move |_| {
                                        if page_focus.get_untracked() == Some(item) {
                                            row_ref.set_accessibility_focus();
                                            page_focus.set(None);
                                        }
                                    }));
                                }
                            });
                            dynamic(move || {
                                menu_row(
                                    store,
                                    kit,
                                    touch,
                                    style,
                                    panel,
                                    at,
                                    action.get().unwrap_or_default(),
                                )
                                .element_ref(&row_ref)
                            })
                        })
                        .keys(move || {
                            panel.with(|p| p.rows.iter().map(|r| r.key).collect::<Vec<_>>())
                        })
                        .estimated_item_size(list_rows::pitch(size, ROW))
                        .element_ref(&list)
                        .absolute()
                        .inset_0(),
                    ),
            )
            .child(sports_hint(kit, size, panel))
    };
    let panel_body: AnyElement = {
        #[cfg(feature = "mixed-screens")]
        if let Some(hooks) = mixed {
            let render = hooks.menu_renderer;
            when(
                move || {
                    open()
                        && (!panel.with(|p| p.sports_panel) || renders_sports_menu(store))
                        && render.get().is_some()
                },
                move || {
                    let frame = (hooks.bind_menu)(
                        hooks.surface,
                        MenuPanelModel::<PLAYLIST>::new(
                            store,
                            kit,
                            computed(menu_hidden),
                            computed(move || MenuLayout::from_kit(kit, size)),
                        ),
                        touch,
                    );
                    // The ordinary renderer has no Back control. Keep the native
                    // heading and remote hint around just the option rows.
                    let options =
                        move || panel.with(|p| p.sports_panel) && game_sheet(store).is_none();
                    view()
                        .flex_1()
                        .min_h(px(0.0))
                        .child(when(options, move || {
                            heading_band(store, kit, touch, style, panel)
                        }))
                        .child(dynamic(move || {
                            let render = render.get()?;
                            let frame = frame.get();
                            (frame.open && frame.mount != 0).then(|| {
                                let kind = if PLAYLIST { "playlist-menu" } else { "menu" };
                                render
                                    .render(
                                        format!("{kind}:{}:{}", frame.surface, frame.mount),
                                        frame,
                                    )
                                    .flex_1()
                                    .min_h(px(0.0))
                            })
                        }))
                        .child(when(options, move || sports_hint(kit, size, panel)))
                },
            )
            .otherwise(native_body)
            .into_element()
        } else {
            native_body().into_element()
        }
        #[cfg(not(feature = "mixed-screens"))]
        {
            native_body().into_element()
        }
    };
    view()
        .absolute()
        .inset_0()
        .flex_row()
        // The description popover is in it and shows without the menu.
        .test_id("menu-layer")
        .accessibility_elements_hidden(move || !layer_open() || layer_covered())
        .opacity(move || if layer_open() { 1.0_f32 } else { 0.0 })
        .pointer_events(move || {
            if layer_open() {
                PointerEvents::Auto
            } else {
                PointerEvents::None
            }
        })
        .child(
            view()
                .flex_1()
                .bg(tint(0x000000, 0x80))
                .accessibility_elements_hidden(menu_hidden)
                .opacity(menu_opacity)
                .on_press(move || {
                    touch.notify();
                    store.close();
                }),
        )
        .child(
            view()
                .test_id("menu-panel")
                .w(move || {
                    if game_sheet(store).is_some() {
                        let width = crate::kit::viewport::size().width.0;
                        px((width * 0.39).max(size.whole(480.)).min(width))
                    } else {
                        px(panel_width(size))
                    }
                })
                .accessibility_elements_hidden(menu_hidden)
                .opacity(menu_opacity)
                .pt_safe_area()
                .px(px(12.0))
                .py(px(16.0))
                .bg(move || {
                    #[cfg(feature = "mixed-screens")]
                    if mixed.is_some() && !style.sports.get() && crate::mixed::own_menu() {
                        return rgba(0);
                    }
                    rgb(style.colors().panel(kit.with_theme(|t| t.background.panel)))
                })
                .child(panel_body),
        )
        .child(description(
            store,
            kit,
            touch,
            description_hidden,
            description_bottom,
            #[cfg(feature = "mixed-screens")]
            mixed.map(|h| (h.surface, h.description_renderer, h.bind_description)),
        ))
}

/// The panel's heading band: a game's league above its matchup, with a
/// visible ‹ Back for pointer and touch on panels that ask for one.
fn sports_hint(kit: Kit, size: Scale, panel: Memo<MenuPanelView>) -> impl IntoElement {
    when(
        move || kit.keys_shown() && panel.with(|p| p.hint.is_some()),
        move || {
            let hint = move || panel.with(|p| p.hint.clone().unwrap_or_default());
            let font = move || tv_hint_size(size.text_px(HEADER_BODY));
            view()
                .test_id("menu-hint")
                .accessible(false)
                .flex_shrink(0.0)
                .px(move || size.px(list_rows::INSET))
                .pt(move || size.px(8.0))
                .child(paint(
                    move || DisplayRow {
                        role: "sports-menu-hint".into(),
                        title: hint(),
                        font_size: font().0,
                        ..Default::default()
                    },
                    move || {
                        ui_kit::body(size, hint)
                            .text_size(font)
                            .accessible(false)
                            .text_color(Mark::Plain.secondary())
                    },
                ))
        },
    )
}

fn heading_band(
    store: MenuStore,
    kit: Kit,
    touch: TouchHook,
    style: NativeMenuStyle,
    panel: Memo<MenuPanelView>,
) -> View {
    let size = style.size;
    let heading = move || panel.with(|p| p.fixed_heading.clone().unwrap_or_default());
    let heading_width = signal(0.0_f32);
    let has_matchup = move || panel.with(|p| p.matchup.is_some());
    let fitted_heading = computed(move || {
        let width = heading_width.get();
        panel.with(|p| {
            p.matchup
                .as_ref()
                .filter(|_| width > 0.0)
                .map_or_else(heading, |matchup| {
                    let measure = text_width(size, TITLE, SANS, 400);
                    matchup.panel_title(|text| text.lines().all(|line| measure(line) <= width))
                })
        })
    });
    let kicker = move || panel.with(|p| p.kicker.clone());
    let state = move || panel.with(|p| p.state.clone());
    let score = move || panel.with(|p| p.score.clone());
    view()
        .flex_shrink(0.0)
        .flex_row()
        .items_center()
        .gap(move || size.px(10.0))
        .px(move || size.px(list_rows::INSET))
        .py(move || size.px(12.0))
        .bg(move || {
            rgb(style
                .colors()
                .panel(kit.with_theme(|theme| theme.background.alt)))
        })
        .child(when(
            move || kit.back_controls() && panel.with(|p| p.back),
            move || {
                ui_kit::round_back(
                    36.0,
                    4.0,
                    || tint(0xffffff, crate::theme::RESTING_ALPHA),
                    || tr("Back"),
                    move || {
                        touch.notify();
                        store.back();
                    },
                )
                .size(move || {
                    px(if ui_kit::touch_surface() {
                        ui_kit::TOUCH
                    } else {
                        36.0
                    })
                })
                .test_id("menu-back")
            },
        ))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .child(when(
                    move || kicker().is_some(),
                    move || {
                        ui_kit::caption(size, move || kicker().unwrap_or_default())
                            .test_id("menu-kicker")
                            .text_color(Mark::Plain.secondary())
                            .number_of_lines(1)
                    },
                ))
                .child(
                    ui_kit::title(size, move || fitted_heading.get())
                        .test_id("menu-title")
                        .text_color(move || rgb(style.colors().accent(LIST_TEXT)))
                        .role(AccessibilityRole::Header)
                        .label(heading)
                        .on_layout(move |bounds: &Bounds<Points>| {
                            heading_width.set(bounds.size.width.0)
                        })
                        .number_of_lines(move || match store.sports_panel() {
                            Some((iptv_presentation::sports::Panel::Absence(_), _)) => 0_u32,
                            _ if kicker().is_some() => 2_u32,
                            _ => 1_u32,
                        })
                        .text_overflow(move || {
                            if has_matchup() {
                                nsh_core::EllipsizeMode::Clip
                            } else {
                                nsh_core::EllipsizeMode::default()
                            }
                        })
                        .text_size(move || {
                            if has_matchup() {
                                fitted_heading.with(|title| {
                                    text_size_to_fit(
                                        size,
                                        TITLE,
                                        SANS,
                                        400,
                                        title,
                                        heading_width.get(),
                                    )
                                })
                            } else {
                                size.text_px(TITLE)
                            }
                        }),
                )
                .child(when(
                    move || state().is_some(),
                    move || {
                        ui_kit::caption(size, move || state().unwrap_or_default())
                            .test_id("menu-game-state")
                            .text_color(Mark::Plain.secondary())
                            .number_of_lines(1)
                    },
                ))
                .child(when(
                    move || score().is_some(),
                    move || {
                        list_rows::name(size, move || score().unwrap_or_default())
                            .test_id("menu-game-score")
                            .font_weight(MEDIUM)
                            .text_color(rgb(LIST_TEXT))
                            .number_of_lines(0)
                    },
                )),
        )
}

fn menu_row(
    store: MenuStore,
    kit: Kit,
    touch: TouchHook,
    style: NativeMenuStyle,
    panel: Memo<MenuPanelView>,
    at: Position,
    (item, has_answer): (Option<MenuItem>, bool),
) -> View {
    let size = style.size;
    let row = move || panel.with(|p| p.rows.get(at.index()).cloned());
    let focused = move || kit.keys_shown() && panel.with(|p| p.focus) == Some(at.index());
    let mark = move || Mark::of(focused(), false);
    let heading = move || row().is_some_and(|r| r.is_heading);
    let playlist_checked = move || row().and_then(|r| r.playlist_checked);
    let title = move || row().map(|r| r.title).unwrap_or_default();
    let subtitle = move || row().map(|r| r.subtitle).unwrap_or_default();
    let accessible_label = move || {
        let subtitle = subtitle();
        if subtitle.is_empty() {
            title()
        } else {
            format!("{} · {}", title(), subtitle)
        }
    };
    let wraps = move || row().is_some_and(|r| r.wraps);
    let well = move || row().and_then(|r| r.well);
    let tag = move || row().and_then(|r| r.tag);
    let accessible_label = move || {
        let label = accessible_label();
        match tag() {
            Some(tag) => format!("{label} · {}", tag_text(tag)),
            None => label,
        }
    };
    let name = move || {
        let name = list_rows::name(size, title)
            .number_of_lines(move || if wraps() { 0_u32 } else { 1 })
            .min_w(px(0.0))
            // Headings in the lists' heading size.
            .text_size(move || size.text_px(if heading() { SECTION } else { LIST_ITEM }))
            .text_color(move || match row() {
                Some(r) if r.is_heading => mark().secondary(),
                Some(r) if r.info && r.well.is_some() => mark().text(),
                Some(r) if r.info => mark().secondary(),
                Some(r) if r.enabled => mark().text(),
                _ => mark().disabled(),
            });
        reserve_wrapped_text_height(name, wraps)
    };
    // Never project a feed, source or channel label. A recycled position can
    // already point at another item while the previous label is being removed.
    let name = if matches!(
        item,
        Some(MenuItem::Sports(
            SportsItem::SaveTeamChannels(_)
                | SportsItem::AutomaticFeed
                | SportsItem::PreviousChannels
                | SportsItem::ShowMoreChannels
        ))
    ) {
        view()
            .flex_1()
            .min_w(px(0.0))
            .child(paint(
                move || {
                    let Some(current) = row().filter(|r| r.item == item) else {
                        return DisplayRow::default();
                    };
                    DisplayRow {
                        role: "sports-menu-action".into(),
                        title: current.title,
                        focused: focused(),
                        disabled: !current.enabled,
                        font_size: size.text_px(LIST_ITEM).0,
                        ..Default::default()
                    }
                },
                name,
            ))
            .into_element()
    } else {
        name().flex_1().into_element()
    };
    let content = list_rows::row_minimum(
        size,
        move || {
            if subtitle().is_empty() {
                ROW
            } else {
                list_rows::ROW_TWO
            }
        },
        || Mark::Plain,
    )
    .rounded(move || px(style.colors().radius(RADIUS)))
    .bg(move || match mark() {
        Mark::Focused => rgb(style.colors().focus(FOCUSED_CELL)),
        other => other.bg(),
    })
    .justify_center()
    .py(move || size.px(if wraps() { 5.0 } else { 0.0 }))
    .role(move || match row() {
        Some(r) if r.is_heading => AccessibilityRole::Header,
        Some(r) if r.info => AccessibilityRole::Text,
        Some(r) if r.playlist_checked.is_some() => AccessibilityRole::Checkbox,
        _ => AccessibilityRole::Menuitem,
    })
    .label(accessible_label)
    .disabled(move || row().is_some_and(|r| !r.is_heading && !r.info && !r.enabled))
    .accessibility_state(move || AccessibilityState {
        selected: focused(),
        checked: playlist_checked().map(|on| if on { Checked::True } else { Checked::False }),
        ..Default::default()
    })
    .child(
        view()
            .flex_row()
            .items_center()
            .child(when(
                move || playlist_checked().is_some(),
                move || {
                    ui_kit::playlist_checkbox_kit(
                        kit,
                        size,
                        || true,
                        move || playlist_checked() == Some(true),
                        mark,
                    )
                    .mr(move || size.px(12.0))
                },
            ))
            .child(when(
                move || well().is_some(),
                move || {
                    view()
                        .test_id("menu-well")
                        .min_w(move || size.px(44.0))
                        .h(move || size.px(30.0))
                        .px(move || size.px(6.0))
                        .mr(move || size.px(12.0))
                        .items_center()
                        .justify_center()
                        .rounded(px(crate::theme::RADIUS))
                        .bg(move || rgb(kit.with_theme(|theme| theme.background.alt)))
                        .child(
                            ui_kit::caption(size, move || well().unwrap_or_default())
                                .font_weight(crate::kit::fonts::MEDIUM)
                                .text_color(rgb(LIST_TEXT))
                                .number_of_lines(1),
                        )
                },
            ))
            .child(name)
            .child(when(
                move || tag().is_some(),
                move || {
                    ui_kit::caption(size, move || tag().map(tag_text).unwrap_or_default())
                        .test_id("menu-tag")
                        .ml(move || size.px(8.0))
                        .text_color(move || match tag() {
                            Some(PanelTag::Verified | PanelTag::Confirmed) => mark().text(),
                            _ => mark().secondary(),
                        })
                        .number_of_lines(1)
                },
            )),
    )
    .child(when(
        move || !subtitle().is_empty(),
        move || {
            let wraps = move || tag().is_none();
            reserve_wrapped_text_height(
                ui_kit::caption(size, subtitle)
                    .number_of_lines(move || if wraps() { 0_u32 } else { 1 })
                    .text_color(move || mark().secondary()),
                wraps,
            )
        },
    ));
    if let Some(item) = item {
        let content = content.on_press(move || {
            touch.notify();
            store.perform(item, MenuActivation::SELECT);
        });
        if has_answer {
            content
                .on_long_press(move || {
                    touch.notify();
                    store.perform(item, MenuActivation::CONTEXT);
                })
                .on_context_menu(move |_: &nsh_core::ContextMenuEvent| {
                    touch.notify();
                    store.perform(item, MenuActivation::CONTEXT);
                })
        } else {
            content
        }
    } else {
        content.focusable(false)
    }
}

fn reserve_wrapped_text_height(text: Text, wraps: impl Fn() -> bool + Copy + 'static) -> Text {
    let height = signal(0.0_f32);
    text.min_h(move || px(if wraps() { height.get() } else { 0.0 }))
        .on_text_layout(move |layout| {
            if wraps() {
                // Recycled menu rows must reserve the height at their final text width.
                let height_now = layout
                    .lines()
                    .iter()
                    .map(|line| line.height.0)
                    .sum::<f32>()
                    .ceil();
                if height.get_untracked() != height_now {
                    height.set(height_now);
                }
            }
        })
}

fn tag_text(tag: PanelTag) -> &'static str {
    match tag {
        PanelTag::Verified => tr("Verified"),
        PanelTag::NotVerified => tr("Not verified"),
        PanelTag::Confirmed => tr("Confirmed by you"),
    }
}

/// The description popover. Back or a tap closes it.
fn description(
    store: MenuStore,
    kit: Kit,
    touch: TouchHook,
    description_hidden: impl Fn() -> bool + Copy + 'static,
    description_bottom: impl Fn() -> f32 + Copy + 'static,
    #[cfg(feature = "mixed-screens")] mixed: Option<MixedDescriptionHooks>,
) -> impl IntoElement {
    let size = Scale::new();
    let desc = computed(move || store.description_view());
    let shown = move || desc.with(Option::is_some);
    let scrolling = store.description_scroll();
    effect(move || {
        if store.is_description_open() {
            scrolling.reset();
        }
    });
    let native_card = move || {
        view()
            .gap(px(10.0))
            .p(px(24.0))
            .rounded(px(RADIUS_LARGE))
            .bg(move || rgb(kit.with_theme(|t| t.background.panel)))
            .child(
                text(move || {
                    desc.with(|d| d.as_ref().map(|d| d.title.clone()).unwrap_or_default())
                })
                .font_family(SANS)
                .font_weight(MEDIUM)
                .text_size(move || size.text_px(TITLE))
                .text_color(rgb(LIST_TEXT)),
            )
            .child(
                text(move || {
                    desc.with(|d| d.as_ref().map(|d| d.subtitle.clone()).unwrap_or_default())
                })
                .font_family(SANS)
                .text_size(move || size.text_px(HEADER_TIMES))
                .text_color(Mark::Plain.secondary()),
            )
            .child(
                text(move || desc.with(|d| d.as_ref().map(|d| d.body.clone()).unwrap_or_default()))
                    .font_family(SANS)
                    .text_size(move || size.text_px(HEADER_BODY))
                    .text_color(rgb(LIST_TEXT)),
            )
            .child(when(
                move || desc.with(|d| d.as_ref().is_some_and(|d| d.can_record)),
                move || {
                    ui_kit::button_kit(
                        kit,
                        touch,
                        size,
                        tr("Record"),
                        || true,
                        move || store.record_description(),
                    )
                },
            ))
    };
    let card_body: AnyElement = {
        #[cfg(feature = "mixed-screens")]
        if let Some((surface, render, bind_description)) = mixed {
            when(
                move || shown() && render.get().is_some(),
                move || {
                    let frame = bind_description(
                        surface,
                        DescriptionModel::new(
                            store,
                            computed(description_hidden),
                            computed(move || MenuLayout::from_kit(kit, size)),
                        ),
                        touch,
                    );
                    view().w_full().child(dynamic(move || {
                        let render = render.get()?;
                        let frame = frame.get();
                        (frame.open && frame.mount != 0).then(|| {
                            render
                                .render(
                                    format!("description:{}:{}", frame.surface, frame.mount),
                                    frame,
                                )
                                .w_full()
                        })
                    }))
                },
            )
            .otherwise(native_card)
            .into_element()
        } else {
            native_card().into_element()
        }
        #[cfg(not(feature = "mixed-screens"))]
        {
            native_card().into_element()
        }
    };
    view()
        .absolute()
        .inset_0()
        .items_end()
        .pt_safe_area()
        .px(px(40.0))
        .pt(px(40.0))
        .pb(move || px(description_bottom()))
        .bg(move || tint(0x000000, if shown() { 0x80 } else { 0 }))
        .test_id("description-layer")
        .accessibility_elements_hidden(description_hidden)
        .opacity(move || if shown() { 1.0_f32 } else { 0.0 })
        .pointer_events(move || {
            if shown() {
                PointerEvents::Auto
            } else {
                PointerEvents::None
            }
        })
        .on_press(move || {
            touch.notify();
            store.close();
        })
        // Keep the exit reachable even when a long synopsis scrolls.
        .child(when(
            move || shown() && ui_kit::touch_surface() && !description_hidden(),
            move || {
                ui_kit::button_kit(
                    kit,
                    touch,
                    size,
                    move || tr("Close"),
                    || false,
                    move || {
                        if !description_hidden() {
                            store.close();
                        }
                    },
                )
                .test_id("description-close")
                .min_h(px(ui_kit::TOUCH))
                .bg(move || rgb(kit.with_theme(|t| t.background.alt)))
                .flex_shrink(0.0)
            },
        ))
        .child(
            scrolling
                .view()
                .test_id("description-scroll")
                .flex_shrink(1.0)
                .min_h(px(0.0))
                .max_h(percentage(1.0))
                .max_w(percentage(1.0))
                .w(px(480.0))
                .child(card_body),
        )
}
