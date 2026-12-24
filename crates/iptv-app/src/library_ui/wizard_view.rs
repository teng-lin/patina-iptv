//! The first-run / add-playlist wizard screen.
//!
//! Pure view over [`WizardStore`] — holds no `Ui`, no runtime/settings
//! references, no `WindowSet`, and no sibling feature imports.

mod entry;
#[cfg(feature = "mixed-screens")]
pub(crate) mod model;

use iptv_presentation::wizard::{Field, Notice, PlaylistKind, Shown, Target, WizardEvent};
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::i18n::tr;
use crate::kit::list_rows::Mark;
use crate::kit::scale::Scale;
use crate::kit::setup_view;
#[cfg(any(test, not(patina_embedded_ui)))]
use crate::kit::ui_kit::icons::{self, Icon};
use crate::kit::ui_kit::{self, ERROR};
use crate::kit::wizard_words as words;
use crate::stores::wizard::{WizardScreen, WizardStore};
use crate::theme::{LIST_TEXT, RADIUS, RESTING_ALPHA};
use crate::tint;

const WHITE: u32 = 0xFFFFFF;

pub(crate) fn layer(
    store: WizardStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
    away_in_sports: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    let screen = computed(move || store.screen());
    let editing = computed(move || store.is_editing());
    when(
        move || screen.get().is_some() && !away_in_sports(),
        move || {
            view()
                .absolute()
                .inset_0()
                .test_id("wizard-layer")
                .bg(move || rgb(kit.with_theme(|t| t.background.window)))
                .accessibility_elements_hidden(covered)
                .child(dynamic(move || {
                    let shown = screen.get();
                    // Built untracked: only a change of screen rebuilds it.
                    untracked(move || {
                        native_page(cfg!(patina_embedded_ui), shown, store, kit, touch, covered)
                    })
                }))
                .child(when(
                    move || editing.get(),
                    move || entry::sheet(store, kit, touch, covered),
                ))
        },
    )
}

#[cfg(feature = "mixed-screens")]
type StepRenderer = Prop<Option<Renderer<model::WizardFrame>>>;

#[cfg(feature = "mixed-screens")]
pub(crate) type WizardRenderer = (StepRenderer, StepRenderer);

#[cfg(feature = "mixed-screens")]
pub(crate) fn mixed_layer(
    render: Option<WizardRenderer>,
    bind: impl Fn(model::Model) -> Memo<model::WizardFrame> + Copy + 'static,
    store: WizardStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
    away_in_sports: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    mixed_layer_with_policy(
        cfg!(patina_embedded_ui),
        render,
        bind,
        store,
        kit,
        touch,
        covered,
        away_in_sports,
    )
}

#[cfg(feature = "mixed-screens")]
#[allow(clippy::too_many_arguments)]
fn mixed_layer_with_policy(
    strict: bool,
    render: Option<WizardRenderer>,
    bind: impl Fn(model::Model) -> Memo<model::WizardFrame> + Copy + 'static,
    store: WizardStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
    away_in_sports: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    let Some((choices, steps)) = render else {
        return layer(store, kit, touch, covered, away_in_sports).into_element();
    };
    let screen = computed(move || store.screen());
    let editing = computed(move || store.is_editing());
    when(
        move || screen.get().is_some() && !away_in_sports(),
        move || {
            view()
                .absolute()
                .inset_0()
                .test_id("wizard-layer")
                .bg(move || rgb(kit.with_theme(|t| t.background.window)))
                .accessibility_elements_hidden(covered)
                .child(dynamic(move || {
                    let shown = screen.get();
                    let choice =
                        matches!(shown, Some(WizardScreen::Empty | WizardScreen::ChooseType));
                    let render = if choice { choices } else { steps };
                    let use_tsx = render.get().is_some() && !editing.get();
                    untracked(move || {
                        if let Some(screen) = shown.filter(|_| use_tsx) {
                            let model =
                                model::Model::mount(store).with_kit(kit).with_cover(covered);
                            let frame = bind(if choice {
                                model
                            } else {
                                model.with_step(screen, touch)
                            });
                            dynamic(move || {
                                let render = render.get()?;
                                let frame = frame.get();
                                frame.open.then(|| {
                                    let key = format!("{}:{}", frame.surface, frame.mount);
                                    view()
                                        .absolute()
                                        .inset_0()
                                        .pt_safe_area()
                                        .pb_safe_area()
                                        .px_safe_area()
                                        .child(render.render(key, frame).flex_1())
                                })
                            })
                            .into_element()
                        } else {
                            native_page(strict, shown, store, kit, touch, covered)
                        }
                    })
                }))
                .child(when(
                    move || editing.get(),
                    move || entry::sheet(store, kit, touch, covered),
                ))
        },
    )
    .into_element()
}

/// A page drawn by Rust. Embedded builds require the TSX Welcome and Source
/// type pages at startup and leave the Rust copies out, so losing that
/// renderer later (`strict`) covers the page with the unavailable message.
/// The form and the pages after it keep their Rust copies: the bundle's
/// setup steps are optional.
fn native_page(
    strict: bool,
    shown: Option<WizardScreen>,
    store: WizardStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> AnyElement {
    #[cfg(feature = "mixed-screens")]
    if strict && matches!(shown, Some(WizardScreen::Empty | WizardScreen::ChooseType)) {
        return crate::kit::missing_renderer(covered);
    }
    #[cfg(not(feature = "mixed-screens"))]
    let _ = strict;
    match shown {
        #[cfg(any(test, not(patina_embedded_ui)))]
        Some(WizardScreen::Empty) => empty(store, kit, touch).into_element(),
        #[cfg(any(test, not(patina_embedded_ui)))]
        Some(WizardScreen::ChooseType) => choose_type(store, kit, touch).into_element(),
        #[cfg(all(patina_embedded_ui, not(test)))]
        Some(WizardScreen::Empty | WizardScreen::ChooseType) => {
            crate::kit::missing_renderer(covered)
        }
        Some(WizardScreen::Form(kind)) => form(store, kit, touch, kind).into_element(),
        Some(WizardScreen::Processing) => processing(store, kit, touch).into_element(),
        Some(WizardScreen::Succeeded) => succeeded(store, kit, touch, covered).into_element(),
        Some(WizardScreen::Failed) | None => failed(store, kit, touch).into_element(),
    }
}

fn focused(store: WizardStore, kit: Kit, target: Target) -> bool {
    show_focus(kit, target == Target::Done) && store.focus() == Some(target)
}

// A tap during setup can leave a TV in touch mode. Keep its sole completion
// action visible to the remote without changing input mode or taking key focus.
fn show_focus(kit: Kit, succeeded: bool) -> bool {
    kit.keys_shown() || (succeeded && crate::kit::scale::tv())
}

/// A button for `target`, revealed when the keys focus it.
fn wizard_button(
    store: WizardStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    label: impl Fn() -> &'static str + Copy + 'static,
    scrolling: ui_kit::FocusScroll,
    target: Target,
) -> View {
    let has_focus = move || focused(store, kit, target);
    scrolling.control(
        ui_kit::button_kit(kit, touch, size, label, has_focus, move || {
            store.send(WizardEvent::Tap(target))
        }),
        has_focus,
    )
}

#[cfg(any(test, not(patina_embedded_ui)))]
#[allow(clippy::too_many_arguments)]
fn choice(
    store: WizardStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    scrolling: ui_kit::FocusScroll,
    target: Target,
    title: impl Fn() -> &'static str + Copy + 'static,
    detail: impl Fn() -> &'static str + Copy + 'static,
    icon: Option<Icon>,
) -> View {
    let has_focus = move || focused(store, kit, target);
    let mark = move || Mark::of(has_focus(), false);
    let background = move || {
        if has_focus() {
            mark().bg()
        } else {
            rgb(kit.with_theme(|t| t.background.alt))
        }
    };
    scrolling.control(
        view()
            .role(AccessibilityRole::Button)
            .accessible(true)
            .label(move || title().to_owned())
            .hint(detail)
            .flex_row()
            .items_center()
            .gap(move || size.px(12.0))
            .p(move || size.px(14.0))
            .rounded(px(RADIUS))
            .bg(background)
            .on_press(move || {
                touch.notify();
                store.send(WizardEvent::Tap(target));
            })
            .children(icon.map(|icon| {
                svg(icons::src(icon))
                    .size(move || size.px(24.0))
                    .flex_shrink_0()
                    .text_color(move || mark().text())
            }))
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .gap(move || size.px(4.0))
                    .child(
                        ui_kit::body(size, title)
                            .font_weight(crate::kit::fonts::MEDIUM)
                            .text_color(move || mark().text()),
                    )
                    .child(ui_kit::caption(size, detail).text_color(move || mark().secondary())),
            )
            .child(
                ui_kit::label(size, "›")
                    .accessible(false)
                    .text_color(move || mark().text()),
            ),
        has_focus,
    )
}

#[cfg(any(test, not(patina_embedded_ui)))]
fn empty(store: WizardStore, kit: Kit, touch: TouchHook) -> View {
    let size = Scale::new();
    let scrolling = ui_kit::FocusScroll::new();
    // Live: Android reports its document pickers after this is built.
    let can_restore = move || store.can_restore();
    let can_sync = move || store.can_sync();
    let content = view()
        .gap(move || size.px(10.0))
        .child(
            choice(
                store,
                kit,
                touch,
                size,
                scrolling,
                Target::AddPlaylist,
                || tr("Add a playlist"),
                || tr("Use a link, a file, or a provider login"),
                Some(Icon::ChannelList),
            )
            .test_id("wizard-welcome-add"),
        )
        .child(when(can_sync, move || {
            choice(
                store,
                kit,
                touch,
                size,
                scrolling,
                Target::SyncDevice,
                || tr("Import from another device"),
                || tr("Copy playlists, favorites and history over. No account needed."),
                Some(Icon::BackToApp),
            )
            .test_id("wizard-welcome-sync")
        }))
        .child(when(can_restore, move || {
            choice(
                store,
                kit,
                touch,
                size,
                scrolling,
                Target::RestoreBackup,
                || tr("Restore a backup"),
                || tr("Open a Patina or TiviMate backup"),
                Some(Icon::BackToApp),
            )
            .test_id("wizard-welcome-restore")
        }))
        .child(when(
            move || store.can_explore_sports(),
            move || {
                choice(
                    store,
                    kit,
                    touch,
                    size,
                    scrolling,
                    Target::ExploreSports,
                    || tr("Explore Sports"),
                    || tr("Browse fixtures before adding a playlist"),
                    None,
                )
                .test_id("wizard-welcome-sports")
            },
        ));
    setup_view::frame_kit(
        kit,
        size,
        || tr("Library setup"),
        scrolling,
        setup_view::columns(
            size,
            setup_view::intro(
                size,
                || tr("Set up your library"),
                move || {
                    if can_restore() || can_sync() {
                        tr("Add a playlist from your TV provider, or bring your library over from another Patina installation.")
                    } else {
                        tr("Add a playlist from your TV provider.")
                    }
                },
            ),
            content,
        )
        .test_id("wizard-welcome"),
    )
}

#[cfg(any(test, not(patina_embedded_ui)))]
fn choose_type(store: WizardStore, kit: Kit, touch: TouchHook) -> View {
    let size = Scale::new();
    let scrolling = ui_kit::FocusScroll::new();
    let content = view()
        .gap(move || size.px(8.0))
        .children(store.kinds().into_iter().map(|kind| {
            choice(
                store,
                kit,
                touch,
                size,
                scrolling,
                Target::Kind(kind),
                move || words::kind_title(kind),
                move || words::kind_detail(kind),
                None,
            )
            .accessibility_state(move || AccessibilityState {
                selected: store.kind() == Some(kind),
                ..AccessibilityState::default()
            })
        }))
        .child(
            wizard_button(
                store,
                kit,
                touch,
                size,
                || tr("Back"),
                scrolling,
                Target::Back,
            )
            .self_start()
            .test_id("wizard-source-back"),
        );
    setup_view::frame_kit(
        kit,
        size,
        || tr("Library setup"),
        scrolling,
        setup_view::columns(
            size,
            setup_view::intro(
                size,
                || tr("Source type"),
                || tr("What did your provider give you?"),
            ),
            content,
        )
        .test_id("wizard-source-picker"),
    )
}

/// The field's value and error as the form shows them. A chosen file whose
/// copy is still being written shows its name at once, with "saving…".
fn field_state_shown(
    store: WizardStore,
    field: Field,
) -> (String, Option<iptv_presentation::wizard::FieldError>) {
    let (value, error) = store.field_state(field);
    match (field, store.saving_file()) {
        (Field::PlaylistFile, Some(name)) => (format!("{name}, {}", tr("saving…")), error),
        _ => (value, error),
    }
}

fn shown_value(field: Field, value: &str) -> String {
    if value.is_empty() {
        return String::new();
    }
    match field {
        // The file field holds the app's copy; its name is what matters.
        Field::PlaylistFile => value.rsplit(['/', '\\']).next().unwrap_or(value).to_owned(),
        Field::EpgUrl => crate::kit::guide_source::masked_link(value),
        _ if field.is_masked(Shown::Form) => "•".repeat(value.chars().count().clamp(4, 16)),
        _ => value.to_owned(),
    }
}

// Native fallback uses FocusScroll. An embedded field asks its enclosing
// TSX scroll view to reveal it, without exposing any field content to JS.
#[derive(Clone, Copy)]
enum FieldHost {
    Native(ui_kit::FocusScroll),
    #[cfg(feature = "mixed-screens")]
    Embedded(Stored<Box<dyn Fn() -> bool>>),
}

impl FieldHost {
    fn current(self) -> bool {
        match self {
            Self::Native(_) => true,
            #[cfg(feature = "mixed-screens")]
            Self::Embedded(check) => check.try_with(|f| f()).unwrap_or(false),
        }
    }

    fn control(self, control: View, focused: impl Fn() -> bool + Copy + 'static) -> View {
        match self {
            Self::Native(scroll) => scroll.control(control, focused),
            #[cfg(feature = "mixed-screens")]
            Self::Embedded(_) => {
                let node = element_ref();
                let reveal = move || {
                    if focused() {
                        node.reveal(
                            RevealOptions::default()
                                .vertical(ScrollAlignment::Nearest)
                                .animated(false),
                        );
                    }
                };
                effect(reveal);
                control
                    .element_ref(&node)
                    .on_layout(move |_: &Bounds<Points>| reveal())
            }
        }
    }
}

fn form_control(
    store: WizardStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    host: FieldHost,
    target: Target,
) -> View {
    let has_focus = move || focused(store, kit, target);
    view()
        .role(AccessibilityRole::Button)
        .accessible(true)
        .min_h(move || size.px(ui_kit::TOUCH))
        .px(move || size.px(12.0))
        .py(move || size.px(8.0))
        .rounded(px(RADIUS))
        .border_1()
        .border_color(move || ui_kit::field_border_on(kit, has_focus()))
        .bg(move || ui_kit::field_fill_on(kit, has_focus()))
        .justify_center()
        .on_press(move || {
            if !host.current() {
                return;
            }
            touch.notify();
            store.send(WizardEvent::Tap(target));
        })
}

fn source_type(
    store: WizardStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    scrolling: FieldHost,
    kind: PlaylistKind,
) -> View {
    let target = Target::SourceType;
    view()
        .gap(move || size.px(4.0))
        .child(ui_kit::caption(size, || tr("Source type")))
        .child(
            scrolling.control(
                form_control(store, kit, touch, size, scrolling, target)
                    .test_id("wizard-source-type")
                    .label(move || format!("{} · {}", tr("Source type"), words::kind_title(kind)))
                    .accessibility_state(AccessibilityState {
                        expanded: Some(false),
                        has_popup: true,
                        ..AccessibilityState::default()
                    })
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(move || size.px(8.0))
                            .child(
                                ui_kit::body(size, move || words::kind_title(kind))
                                    .flex_1()
                                    .text_color(rgb(LIST_TEXT)),
                            )
                            .child(ui_kit::label(size, "⌄").accessible(false)),
                    ),
                move || focused(store, kit, target),
            ),
        )
}

fn field_row(
    store: WizardStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    scrolling: FieldHost,
    field: Field,
) -> View {
    let target = Target::Field(field);
    let state = move || field_state_shown(store, field);
    let field_control = form_control(store, kit, touch, size, scrolling, target)
        .test_id(match field {
            Field::PlaylistUrl => "wizard-field-PlaylistUrl",
            Field::PlaylistFile => "wizard-field-PlaylistFile",
            Field::EpgUrl => "wizard-field-EpgUrl",
            _ => "wizard-field",
        })
        .flex_1()
        .min_w(px(0.0))
        .label(move || {
            let (raw, error) = state();
            let label = words::label(field);
            let content = shown_value(field, &raw);
            let name = if content.is_empty() {
                label.to_owned()
            } else {
                format!("{label} · {content}")
            };
            if let Some(error) = error {
                format!("{name} · {}", words::field_error(error))
            } else {
                name
            }
        })
        .accessibility_state(move || AccessibilityState {
            invalid: state().1.is_some(),
            ..AccessibilityState::default()
        })
        .child(
            ui_kit::body(size, move || {
                let value = shown_value(field, &state().0);
                if value.is_empty() {
                    words::wizard_placeholder(store.kind(), field).to_owned()
                } else {
                    value
                }
            })
            .number_of_lines(move || if state().0.is_empty() { 0_u32 } else { 1 })
            .text_color(move || {
                if state().0.is_empty() {
                    ui_kit::secondary()
                } else {
                    rgb(LIST_TEXT)
                }
            }),
        );
    view()
        .gap(move || size.px(4.0))
        .child(ui_kit::caption(size, move || words::label(field)))
        .child(
            view()
                .flex_row()
                .gap(move || size.px(8.0))
                .child(scrolling.control(field_control, move || focused(store, kit, target)))
                .children((field == Field::PlaylistUrl).then(|| {
                    {
                        let paste = Target::PastePlaylistLink;
                        let focus = move || focused(store, kit, paste);
                        scrolling.control(
                            ui_kit::button_kit(
                                kit,
                                touch,
                                size,
                                || tr("Paste"),
                                focus,
                                move || {
                                    if scrolling.current() {
                                        store.send(WizardEvent::Tap(paste));
                                    }
                                },
                            ),
                            focus,
                        )
                    }
                    .label(move || format!("{} · {}", tr("Paste"), words::label(field)))
                    .test_id("wizard-paste")
                    .flex_shrink_0()
                })),
        )
        .child(when(
            move || state().1.is_some(),
            move || {
                ui_kit::caption(size, move || state().1.map_or("", words::field_error))
                    .text_color(rgb(ERROR))
            },
        ))
}

fn fields(
    store: WizardStore,
    kit: Kit,
    touch: TouchHook,
    kind: PlaylistKind,
    size: Scale,
    scrolling: FieldHost,
) -> View {
    let expanded = move || store.form_state(kind).optional_expanded;
    let options = Target::OptionalDetails;
    view()
        .gap(move || size.px(12.0))
        .child(source_type(store, kit, touch, size, scrolling, kind))
        .children(
            kind.fields()
                .iter()
                .copied()
                .filter(|field| field.is_required())
                .map(|field| field_row(store, kit, touch, size, scrolling, field)),
        )
        .child(
            scrolling.control(
                form_control(store, kit, touch, size, scrolling, options)
                    .test_id("wizard-options")
                    .label(move || words::optional_details(kind).to_owned())
                    .accessibility_state(move || AccessibilityState {
                        expanded: Some(expanded()),
                        ..AccessibilityState::default()
                    })
                    .flex_row()
                    .items_center()
                    .justify_start()
                    .gap(move || size.px(8.0))
                    .child(
                        ui_kit::label(size, move || if expanded() { "⌄" } else { "›" })
                            .accessible(false),
                    )
                    .child(
                        ui_kit::body(size, move || words::optional_details(kind))
                            .text_color(rgb(LIST_TEXT)),
                    ),
                move || focused(store, kit, options),
            ),
        )
        .child(when(expanded, move || {
            view().gap(move || size.px(12.0)).children(
                kind.fields()
                    .iter()
                    .copied()
                    .filter(|field| !field.is_required())
                    .map(|field| field_row(store, kit, touch, size, scrolling, field)),
            )
        }))
}

fn form_intro(kind: PlaylistKind) -> &'static str {
    match kind {
        PlaylistKind::M3uUrl => tr("Use the M3U or M3U8 link your TV provider gave you."),
        _ => words::kind_detail(kind),
    }
}

fn form_banner(store: WizardStore, kind: PlaylistKind) -> Option<&'static str> {
    let s = store.form_state(kind);
    match (s.notice, s.failure) {
        (Some(Notice::ClipboardEmpty), _) => Some(tr("There is no text to paste.")),
        (Some(Notice::FileNotSaved), _) => {
            Some(tr("That file could not be saved. Choose it again."))
        }
        (None, Some(f)) => Some(words::failure(kind, f)),
        (None, None) => None,
    }
}

fn http_warning() -> &'static str {
    tr("Not encrypted: HTTP can expose your login and viewing activity.")
}

fn form(store: WizardStore, kit: Kit, touch: TouchHook, kind: PlaylistKind) -> View {
    let banner = move || form_banner(store, kind);
    let size = Scale::new();
    let scrolling = ui_kit::FocusScroll::new();
    let submit = Target::Submit;
    let content = fields(store, kit, touch, kind, size, FieldHost::Native(scrolling))
        .child(when(
            move || banner().is_some(),
            move || ui_kit::caption(size, move || banner().unwrap_or("")).text_color(rgb(ERROR)),
        ))
        .child(when(
            move || store.form_state(kind).has_http_url,
            move || ui_kit::caption(size, http_warning()),
        ))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap(move || size.px(10.0))
                .child(
                    scrolling.control(
                        setup_view::primary_kit(
                            kit,
                            touch,
                            size,
                            || tr("Add playlist"),
                            move || focused(store, kit, submit),
                            move || store.send(WizardEvent::Tap(submit)),
                        )
                        .test_id("wizard-submit"),
                        move || focused(store, kit, submit),
                    ),
                )
                .child(wizard_button(
                    store,
                    kit,
                    touch,
                    size,
                    || tr("Back"),
                    scrolling,
                    Target::Back,
                )),
        );
    setup_view::frame_kit(
        kit,
        size,
        || tr("Library setup"),
        scrolling,
        setup_view::columns(
            size,
            setup_view::intro(size, || tr("Add a playlist"), move || form_intro(kind)),
            content,
        )
        .accessibility_elements_hidden(move || store.is_editing())
        .test_id("wizard-form"),
    )
}

fn processing(store: WizardStore, kit: Kit, touch: TouchHook) -> View {
    let state = move || store.processing_state();
    let canceling = move || state().canceling;
    let progress = move || state().progress;
    let percent = move || progress().and_then(|p| p.percent());
    let kind = state().kind;
    let size = Scale::new();
    let scrolling = ui_kit::FocusScroll::new();
    let content = view()
        .gap(move || size.px(12.0))
        .child(
            ui_kit::body(size, move || {
                if canceling() {
                    tr("Canceling…").to_owned()
                } else {
                    words::stage(progress())
                }
            })
            .text_color(rgb(LIST_TEXT)),
        )
        .child(when(
            move || percent().is_some(),
            move || {
                view()
                    .h(px(4.0))
                    .rounded(px(2.0))
                    .bg(tint(WHITE, RESTING_ALPHA * 2))
                    .child(
                        view()
                            .h_full()
                            .rounded(px(2.0))
                            .w(move || percentage(f32::from(percent().unwrap_or(0)) / 100.0))
                            .bg(move || rgb(kit.with_theme(|t| t.accent.light))),
                    )
            },
        ))
        // OK does nothing here (no accidental cancel); Back or a tap cancels.
        .child(when(
            move || !canceling(),
            move || {
                wizard_button(
                    store,
                    kit,
                    touch,
                    size,
                    || tr("Cancel"),
                    scrolling,
                    Target::CancelImport,
                )
                .self_start()
            },
        ));
    setup_view::frame_kit(
        kit,
        size,
        || tr("Library setup"),
        scrolling,
        setup_view::columns(
            size,
            setup_view::intro(
                size,
                || tr("Adding the playlist"),
                move || words::kind_title(kind),
            ),
            content,
        ),
    )
}

fn success_copy(store: WizardStore) -> (&'static str, &'static str, &'static str) {
    if store.kind() != Some(PlaylistKind::Emby) {
        return (
            tr("Playlist added"),
            tr("The guide now shows its channels."),
            tr("Watch"),
        );
    }
    let destination = match store
        .succeeded_counts()
        .and_then(iptv_presentation::wizard::emby_destination)
    {
        Some(iptv_core::vod::Kind::Movie) => tr("Movies"),
        Some(iptv_core::vod::Kind::Series) => tr("Shows"),
        _ => tr("Done"),
    };
    (
        words::kind_title(PlaylistKind::Emby),
        words::kind_detail(PlaylistKind::Emby),
        destination,
    )
}

fn success_counts(store: WizardStore) -> String {
    store
        .succeeded_counts()
        .map(|counts| {
            if store.kind() == Some(PlaylistKind::Emby) {
                words::on_demand_counts(counts).join(" · ")
            } else {
                words::counts(counts)
            }
        })
        .unwrap_or_default()
}

fn succeeded(
    store: WizardStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> View {
    let counts = move || success_counts(store);
    let size = Scale::new();
    let scrolling = ui_kit::FocusScroll::new();
    let done = Target::Done;
    let selected = move || !covered() && focused(store, kit, done);
    setup_view::frame_kit(
        kit,
        size,
        || tr("Library setup"),
        scrolling,
        setup_view::columns(
            size,
            setup_view::intro(
                size,
                move || success_copy(store).0,
                move || success_copy(store).1,
            ),
            view()
                .gap(move || size.px(12.0))
                .child(ui_kit::body(size, counts).text_color(rgb(LIST_TEXT)))
                .child(
                    scrolling.control(
                        setup_view::primary_kit(
                            kit,
                            touch,
                            size,
                            move || success_copy(store).2,
                            selected,
                            move || store.send(WizardEvent::Tap(done)),
                        )
                        // The shared primary fill follows key mode only.
                        .border(move || {
                            size.px(if selected() && !kit.keys_shown() {
                                2.0
                            } else {
                                0.0
                            })
                        })
                        .border_color(Mark::Focused.bg())
                        .accessibility_state(move || AccessibilityState {
                            selected: selected(),
                            ..AccessibilityState::default()
                        })
                        .self_start(),
                        selected,
                    ),
                ),
        ),
    )
}

fn failed(store: WizardStore, kit: Kit, touch: TouchHook) -> View {
    let message = move || {
        store
            .failed_state()
            .map_or("", |(kind, failure)| words::failure(kind, failure))
    };
    let size = Scale::new();
    let scrolling = ui_kit::FocusScroll::new();
    setup_view::frame_kit(
        kit,
        size,
        || tr("Library setup"),
        scrolling,
        setup_view::columns(
            size,
            setup_view::intro(size, || tr("This source cannot be used"), message),
            view().child(
                wizard_button(
                    store,
                    kit,
                    touch,
                    size,
                    || tr("Choose another type"),
                    scrolling,
                    Target::ChooseAnotherType,
                )
                .self_start(),
            ),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_and_file_paths_are_not_shown_in_full() {
        assert_eq!(shown_value(Field::Password, ""), "");
        assert_eq!(shown_value(Field::Username, ""), "");
        assert_eq!(shown_value(Field::Password, "ab"), "••••");
        assert_eq!(shown_value(Field::Username, "ab"), "••••");
        assert_eq!(shown_value(Field::Mac, "00:1A:79:00:00:01"), "•".repeat(16));
        assert_eq!(
            shown_value(Field::PlaylistFile, "/data/files/playlists/1/list.m3u"),
            "list.m3u"
        );
        assert_eq!(
            shown_value(Field::Server, "http://panel.example.test"),
            "http://panel.example.test"
        );
    }

    /// Embedded builds leave the Rust Welcome and Source type pages out.
    /// Losing their renderer covers the page; the form after them, whose
    /// renderer is optional, still draws in Rust.
    #[cfg(feature = "mixed-screens")]
    #[test]
    fn embedded_choice_pages_have_no_rust_copy_and_the_form_keeps_its_own() {
        use super::model::test_support::WizardHarness;
        use crate::kit::facts::{InputFacts, ThemeFacts};
        use iptv_presentation::wizard::PlaylistKind;
        use std::rc::Rc;
        use std::time::Duration;

        #[component]
        fn Pages() -> impl IntoElement {
            let harness = Rc::new(WizardHarness::open_first_run());
            let store = harness.store();
            let kit = Kit::new(
                ThemeFacts::new(signal(crate::theme::Theme::default())),
                InputFacts::new(signal(crate::Input::Pointer)),
            );
            let touch = TouchHook::new(|| {});
            let present = signal(true);
            let page = Renderer::new(|_: &model::WizardFrame| {
                view().test_id("tsx-choice").child(text("TSX choice"))
            });
            let choices = Prop::bind(move || present.get().then(|| page.clone()));
            let steps = Prop::bind(|| None);
            let pane = |id: &'static str, strict: bool, surface: u32| {
                view().flex_1().test_id(id).child(mixed_layer_with_policy(
                    strict,
                    Some((choices, steps)),
                    move |m| {
                        computed(move || model::WizardFrame {
                            surface,
                            open: m.visible(),
                            ..Default::default()
                        })
                    },
                    store,
                    kit,
                    touch,
                    || false,
                    || false,
                ))
            };
            view()
                .w(px(1200.0))
                .h(px(700.0))
                .flex_col()
                .child(
                    view()
                        .flex_row()
                        .child(
                            text("drop")
                                .test_id("drop")
                                .on_press(move || present.set(false)),
                        )
                        .child(
                            text("restore")
                                .test_id("restore")
                                .on_press(move || present.set(true)),
                        )
                        .child(text("types").test_id("types").on_press({
                            let harness = Rc::clone(&harness);
                            move || {
                                store.send(WizardEvent::Tap(Target::AddPlaylist));
                                harness.open_source_type();
                            }
                        }))
                        .child(text("form").test_id("form").on_press(move || {
                            store.send(WizardEvent::Tap(Target::Kind(PlaylistKind::M3uUrl)))
                        })),
                )
                .child(
                    view()
                        .flex_1()
                        .flex_row()
                        .child(pane("embedded", true, 0))
                        .child(pane("native", false, 1)),
                )
        }

        let mut app =
            crate::test_support::headless::Headless::start_controlled(nsh_engine::EngineConfig {
                viewport: nsh_core::Size::new(px(1200.0), px(700.0)),
                ..nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<Pages>())
            })
            .unwrap();
        let gone = Duration::from_secs(5);
        let alert = "id:embedded >> id:renderer-unavailable";

        app.wait_for("id:embedded >> id:tsx-choice").unwrap();
        app.wait_for("id:native >> id:tsx-choice").unwrap();
        app.press("id:drop").unwrap();
        app.wait_for(alert).unwrap();
        app.wait_for("id:native >> id:wizard-welcome").unwrap();
        assert!(
            !app.screen()
                .matches("id:embedded >> id:wizard-welcome")
                .unwrap()
        );

        app.press("id:types").unwrap();
        app.wait_for("id:native >> text:Playlist file").unwrap();
        app.wait_for(alert).unwrap();
        assert!(
            !app.screen()
                .matches("id:embedded >> text:Playlist file")
                .unwrap()
        );

        app.press("id:restore").unwrap();
        app.wait_for("id:embedded >> id:tsx-choice").unwrap();
        app.wait_for_gone(alert, gone).unwrap();

        app.press("id:form").unwrap();
        app.wait_for("id:embedded >> text:Add playlist").unwrap();
        assert!(!app.screen().matches(alert).unwrap());
    }
}
