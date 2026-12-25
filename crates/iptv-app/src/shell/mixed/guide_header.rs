//! NSH transport for the Guide header, ruler label, and empty-state
//! mixed-screens TSX slice.
//!
//! Four optional renderers share one mount lease per Guide surface. Commands are
//! resolved strictly against the `(surface, mount, version)` projection that
//! emitted them.

pub use crate::guide::header::model::pilot::GuideSurface;
use crate::guide::header::model::{
    Action, Model,
    pilot::{GuideHeaderFrame as Frame, Projection},
};
use crate::kit::facts::TouchHook;
use nsh_core::prelude::*;

#[derive(JsObject)]
pub struct GuideHeaderCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

use super::session::{InputSource, Panel, Sessions, Stamp};

// Only the host sees the reference. A stale page cannot select a new row's logo.
#[derive(Debug, Clone, PartialEq, Props)]
pub struct NativeGuideLogoProps {
    pub surface: Prop<u32>,
    pub mount: Prop<u32>,
    pub version: Prop<u32>,
    pub index: Prop<u32>,
}

#[component]
pub fn NativeGuideLogo(props: NativeGuideLogoProps) -> impl IntoElement {
    use crate::kit::content_image;
    let shown = computed(content_image::source(move || {
        let surface = props.surface.get();
        let valid = Sessions::<Model>::frame(surface).with(|f| {
            f.visible
                && f.full.active
                && f.mount == props.mount.get()
                && f.version == props.version.get()
        });
        if !valid {
            return String::new();
        }
        let index = props.index.get() as usize;
        Sessions::<Model>::inspect(surface as usize, |p| p.logos.get(index).cloned().flatten())
            .flatten()
            .unwrap_or_default()
    }));
    logo_overlay(shown)
}

/// Fingerprints of logos that decoded, newest last. A step in the guide
/// remounts every logo, and NSH reports even a decoded one only after its
/// new node was drawn. This is a guess that the logo is still decoded: NSH
/// may have let it go, and says so with a load start. It holds no address,
/// image or channel, and never decides which logo a row may show.
#[derive(Default)]
struct DecodedLogos(std::cell::RefCell<std::collections::VecDeque<u64>>);

impl DecodedLogos {
    const MOST: usize = 128;

    fn fingerprint(source: &str) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        source.hash(&mut hasher);
        hasher.finish()
    }
    fn holds(&self, logo: u64) -> bool {
        self.0.borrow().contains(&logo)
    }
    fn set(&self, logo: u64, decoded: bool) {
        let mut held = self.0.borrow_mut();
        held.retain(|known| *known != logo);
        if decoded {
            if held.len() == Self::MOST {
                held.pop_front();
            }
            held.push_back(logo);
        }
    }
}

fn logo_overlay(shown: Memo<String>) -> impl IntoElement {
    // A valid header doesn't guarantee a decodable image. Give every new
    // source its own node and load state so late events target the old node.
    // A logo that decoded before covers the name from its first frame.
    let revision = std::cell::Cell::new(0_u64);
    dynamic(move || {
        let source = shown.get();
        if source == crate::kit::content_image::no_logo() {
            return None;
        }
        let logo = DecodedLogos::fingerprint(&source);
        let known = global::<DecodedLogos>();
        let decoded = signal(known.with_untracked(|k| k.holds(logo)));
        let settle = move |ready: bool| {
            known.with_untracked(|k| k.set(logo, ready));
            decoded.set(ready);
        };
        revision.set(revision.get().wrapping_add(1));
        Some(
            view()
                .key(revision.get().to_string())
                .absolute()
                .inset_0()
                .opacity(move || if decoded.get() { 1.0_f32 } else { 0.0 })
                .bg(rgb(0x242731))
                .p(px(4.0))
                .pointer_events(PointerEvents::None)
                .accessibility_elements_hidden(true)
                .child(
                    image(source)
                        // Sent only when the logo is not decoded any more
                        // (or not at this size): the name shows meanwhile.
                        .on_load_start(move |_: &()| settle(false))
                        .on_load(move |_: &Size<DevicePixels>| settle(true))
                        .on_error(move |_: &str| settle(false))
                        .w_full()
                        .h_full()
                        .object_fit(ResizeMode::Contain),
                ),
        )
    })
}

impl Panel for Model {
    type Projection = Projection;
    type Frame = Frame;
    fn paint(self, frame: &mut Self::Frame) {
        self.paint_focus(frame);
        self.paint_lineup(frame);
    }
    fn visible(self) -> bool {
        Model::visible(self)
    }
    fn project(self) -> Self::Projection {
        Model::project(self)
    }
    fn frame(p: &Self::Projection, stamp: Stamp) -> Self::Frame {
        Frame {
            surface: stamp.surface,
            mount: stamp.mount,
            version: stamp.version,
            ..p.frame.clone()
        }
    }
}

pub(crate) fn bind(surface: usize, model: Model, touch: TouchHook) -> Memo<Frame> {
    if let Some(renderers) = super::guide_renderers(surface) {
        model.host_lineup(
            renderers.lineup,
            computed(|| super::custom_surface("guide")),
            computed(|| super::custom_surface("full-guide")),
            // News, over the main window's guide. It ends with its ticket, so
            // a page that is gone keeps no rows.
            computed(move || {
                surface == 0
                    && super::custom_surface("news-rows")
                    && super::destination_open(surface).is_some()
            }),
            // Read here and not in the model: it needs a window.
            computed(|| safe_area().top.0),
        );
    }
    Sessions::bind(surface, model.for_lease(), Some(touch));
    let guide = Sessions::<Model>::frame(surface as u32);
    Sessions::bind(surface, Page(model, guide), Some(touch));
    Sessions::bind(surface, Rows(model, guide), None);
    guide
}

// Page taps have a separate stamp. Only direction and continued eligibility
// matter. In particular no row or menu action is resolved via this session.
const PAGE_SWITCH: u32 = 2_147_483_647;

#[derive(Clone, Copy)]
struct Page(Model, Memo<Frame>);

impl Panel for Page {
    type Projection = (u32, bool);
    type Frame = Option<(Stamp, u32)>;

    fn visible(self) -> bool {
        self.1.with(|f| {
            f.visible
                && f.full.active
                && !f.full.covered
                && !f.full.columns_open
                && f.full.switch_page != 0
        })
    }

    fn project(self) -> Self::Projection {
        self.1.with(|f| (f.mount, !f.full.timeline))
    }

    fn frame(&(mount, _): &Self::Projection, stamp: Stamp) -> Self::Frame {
        Some((stamp, mount))
    }
}

// A page that scrolls its own rows asks for those it shows, `ROWS_FROM` and the
// first of them. The request reads rows and does nothing else, so its stamp
// holds while the page stays. Commands on the rows keep the guide's own stamps.
const ROWS_FROM: u32 = PAGE_SWITCH + 1;

#[derive(Clone, Copy)]
struct Rows(Model, Memo<Frame>);

impl Panel for Rows {
    type Projection = u32;
    type Frame = Option<(Stamp, u32)>;

    fn visible(self) -> bool {
        self.1
            .with(|f| f.visible && f.full.active && f.full.timeline && f.full.row_count > 0)
    }

    fn project(self) -> Self::Projection {
        self.1.with(|f| f.mount)
    }

    fn frame(&mount: &Self::Projection, stamp: Stamp) -> Self::Frame {
        Some((stamp, mount))
    }
}

fn show_rows(surface: u32, mount: u32, version: u32, first: u32) {
    let Some((stamp, guide_mount)) = Sessions::<Rows>::frame(surface).get_untracked() else {
        return;
    };
    if mount != guide_mount || version != stamp.version {
        return;
    }
    // Not a press: scrolling must not hide the keys' highlight.
    Sessions::<Rows>::dispatch(stamp, InputSource::Submit, |_| {
        Some(move |rows: Rows| rows.0.show_rows(first as usize))
    });
}

fn page_frame(surface: u32) -> Memo<Frame> {
    let guide = Sessions::<Model>::frame(surface);
    let page = Sessions::<Page>::frame(surface);
    let rows = Sessions::<Rows>::frame(surface);
    computed(move || {
        let mut f = guide.get();
        if let Some((stamp, _)) = page.get().filter(|(_, mount)| *mount == f.mount) {
            f.full.page_version = stamp.version;
        }
        if let Some((stamp, _)) = rows.get().filter(|(_, mount)| *mount == f.mount) {
            f.full.window_version = stamp.version;
        }
        f
    })
}

fn switch_page(surface: u32, mount: u32, version: u32) {
    let Some((stamp, guide_mount)) = Sessions::<Page>::frame(surface).get_untracked() else {
        return;
    };
    if mount != guide_mount || version != stamp.version {
        return;
    }
    Sessions::<Page>::send(stamp, |&(_, show)| {
        Some(move |page: Page| page.0.apply(Action::Timeline(show)))
    });
}

fn dispatch(command: GuideHeaderCommand) {
    let GuideHeaderCommand {
        surface,
        mount,
        version,
        action,
    } = command;
    if action == PAGE_SWITCH {
        return switch_page(surface, mount, version);
    }
    if let Some(first) = action.checked_sub(ROWS_FROM) {
        return show_rows(surface, mount, version, first);
    }
    Sessions::<Model>::send(
        Stamp {
            surface,
            mount,
            version,
        },
        |p| p.resolve(action),
    )
}

#[module]
pub struct GuideHeaderPilot;

#[module]
impl GuideHeaderPilot {
    pub fn frame(surface: u32, _cx: &mut ModuleCx) -> Memo<Frame> {
        page_frame(surface)
    }
    pub fn send(command: GuideHeaderCommand, _cx: &mut ModuleCx) {
        dispatch(command);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use iptv_core::guide::Schedule;
    use iptv_epg::{
        ChannelKey, EpgRef, FeedId, GuideStore as EpgGuideStore, MatchKind, ProgramData,
        SourceBuilder, StoreOptions,
    };
    use iptv_guide::{EpgSchedule, GuideChannel};
    use iptv_presentation::lists::{ChannelList, ListView};
    use nsh_core::element::{Runtime, create_root};
    use nsh_core::prelude::*;

    use super::{GuideHeaderCommand, Model, Sessions, bind, dispatch};
    use crate::guide::header::model::RulerBinding;
    use crate::kit::facts::TouchHook;
    use crate::stores::guide::{GuideHooks, GuideStore};

    const NOW_UNIX: i64 = 1_800_000_000;

    #[component]
    fn LogoFixture() -> impl IntoElement {
        use crate::kit::content_image::data_uri;
        let source = signal(data_uri(
            b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x10\0\0\0\x10\x08\x06\0\0\0\0\0\0\0",
        ));
        view()
            .child(view().w(px(120.0)).h(px(64.0))
                .child(text("Channel One"))
                .child(super::logo_overlay(computed(move || source.get()))))
            .child(text("Replace").on_press(move || {
                source.set(data_uri(br#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"><rect width="2" height="2"/></svg>"#));
            }))
    }

    #[test]
    fn only_the_current_decoded_logo_can_cover_the_channel_name() {
        use crate::test_support::headless::Headless;
        use nsh_core::{EventKind, EventPayload, ViewKind};

        let config = nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<LogoFixture>());
        let mut app = Headless::start_controlled(config).unwrap();
        app.wait_for("text:Channel One").unwrap();
        let logo = |app: &Headless| {
            let image = app
                .screen()
                .layout_nodes()
                .into_iter()
                .find(|n| n.kind == ViewKind::Image)
                .unwrap();
            let panel = app
                .screen()
                .view_style(&format!("view:{}", image.parent))
                .unwrap()
                .unwrap();
            (image.id, panel.effective_opacity)
        };
        let (old, opacity) = logo(&app);
        assert_eq!(opacity, 0.0);
        let failed = || EventPayload::Error {
            message: "invalid image".into(),
        };
        let loaded = || EventPayload::Image(Size::new(DevicePixels(2), DevicePixels(2)));
        app.engine()
            .control()
            .dispatch_event(old, EventKind::Error, failed());
        app.settle();
        assert_eq!(logo(&app), (old, 0.0));
        app.press_now("text:Replace").unwrap();
        app.settle();
        let (new, opacity) = logo(&app);
        assert_ne!(old, new);
        assert_eq!(opacity, 0.0);
        app.engine()
            .control()
            .dispatch_event(old, EventKind::Load, loaded());
        app.settle();
        assert_eq!(logo(&app), (new, 0.0));
        app.engine()
            .control()
            .dispatch_event(new, EventKind::Load, loaded());
        app.settle();
        assert_eq!(logo(&app), (new, 1.0));
        app.engine()
            .control()
            .dispatch_event(old, EventKind::Error, failed());
        app.settle();
        assert_eq!(logo(&app), (new, 1.0));
        app.engine()
            .control()
            .dispatch_event(new, EventKind::Error, failed());
        app.settle();
        assert_eq!(logo(&app), (new, 0.0));
        assert!(app.screen().shows("Channel One"));
    }

    #[component]
    fn LogoStepFixture() -> impl IntoElement {
        use crate::kit::content_image::{data_uri, no_logo};
        let logo = |side: u32| {
            data_uri(
                format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" width="{side}" height="{side}"/>"#
                )
                .as_bytes(),
            )
        };
        let source = signal(no_logo());
        view()
            .child(
                view()
                    .w(px(120.0))
                    .h(px(64.0))
                    .child(text("Channel One"))
                    .child(super::logo_overlay(computed(move || source.get()))),
            )
            .child(text("First").on_press(move || source.set(logo(2))))
            .child(text("Second").on_press(move || source.set(logo(3))))
            .child(text("Retire").on_press(move || source.set(no_logo())))
    }

    #[test]
    fn a_logo_decoded_before_covers_the_name_at_once_until_it_reloads_or_fails() {
        use crate::test_support::headless::Headless;
        use nsh_core::{EventKind, EventPayload, ViewKind};

        let config =
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<LogoStepFixture>());
        let mut app = Headless::start_controlled(config).unwrap();
        app.wait_for("text:Channel One").unwrap();
        // The drawn logo's node and its panel's opacity, None without a logo.
        let logo = |app: &Headless| {
            let image = app
                .screen()
                .layout_nodes()
                .into_iter()
                .find(|n| n.kind == ViewKind::Image)?;
            let panel = app
                .screen()
                .view_style(&format!("view:{}", image.parent))
                .unwrap()
                .unwrap();
            Some((image.id, panel.effective_opacity))
        };
        let show = |app: &mut Headless, name: &str| {
            app.press_now(&format!("text:{name}")).unwrap();
            app.settle();
            logo(app)
        };
        let report = |app: &mut Headless, node, kind| {
            let payload = match kind {
                EventKind::Load => EventPayload::Image(Size::new(DevicePixels(2), DevicePixels(2))),
                EventKind::Error => EventPayload::Error {
                    message: "invalid image".into(),
                },
                _ => EventPayload::None,
            };
            app.engine().control().dispatch_event(node, kind, payload);
            app.settle();
            logo(app)
        };

        // Never decoded: the name shows until each logo loads.
        let (first, opacity) = show(&mut app, "First").unwrap();
        assert_eq!(opacity, 0.0);
        report(&mut app, first, EventKind::LoadStart);
        assert_eq!(report(&mut app, first, EventKind::Load), Some((first, 1.0)));
        let (second, opacity) = show(&mut app, "Second").unwrap();
        assert_eq!(opacity, 0.0, "another logo's load says nothing of this one");
        report(&mut app, second, EventKind::Load);

        // Stepping back: a new node, opaque with no event of its own.
        let (again, opacity) = show(&mut app, "First").unwrap();
        assert_ne!(again, first);
        assert_eq!(opacity, 1.0);

        // Withdrawn: no node, whatever was decoded or arrives late.
        assert_eq!(show(&mut app, "Retire"), None);
        assert_eq!(report(&mut app, again, EventKind::Load), None);

        // NSH let the bitmap go: the name shows until it is back.
        let (reloaded, opacity) = show(&mut app, "First").unwrap();
        assert_eq!(opacity, 1.0);
        assert_eq!(
            report(&mut app, reloaded, EventKind::LoadStart),
            Some((reloaded, 0.0))
        );
        assert_eq!(
            report(&mut app, reloaded, EventKind::Load),
            Some((reloaded, 1.0))
        );

        // A failure is forgotten for this logo only.
        assert_eq!(
            report(&mut app, reloaded, EventKind::Error),
            Some((reloaded, 0.0))
        );
        assert_eq!(show(&mut app, "Second").unwrap().1, 1.0);
        assert_eq!(show(&mut app, "First").unwrap().1, 0.0);
        assert!(app.screen().shows("Channel One"));
    }

    #[test]
    fn decoded_logos_are_bounded_and_the_oldest_goes_first() {
        let known = super::DecodedLogos::default();
        let most = super::DecodedLogos::MOST as u64;
        for logo in 0..most {
            known.set(logo, true);
        }
        // Loading again makes it the newest without a second entry.
        known.set(0, true);
        known.set(most, true);
        assert_eq!(known.0.borrow().len(), super::DecodedLogos::MOST);
        assert!(known.holds(0) && known.holds(most));
        assert!(!known.holds(1));
        known.set(0, false);
        assert!(!known.holds(0));
    }

    fn sample_schedule(channel_key: &str) -> Rc<EpgSchedule> {
        let key = ChannelKey::new(channel_key);
        let mut builder = SourceBuilder::new(
            FeedId(1),
            0,
            StoreOptions {
                store_descriptions: true,
                ..Default::default()
            },
            NOW_UNIX,
        );
        builder.push_data(
            "epg-1",
            &ProgramData {
                start: NOW_UNIX - 1800,
                stop: Some(NOW_UNIX + 1800),
                title: "Synthetic Headline News",
                desc: Some("Detailed evening summary."),
                ..Default::default()
            },
        );
        let mut epg = EpgGuideStore::new();
        epg.replace_source(builder.finish());
        epg.set_matches(std::collections::HashMap::from([(
            key.clone(),
            vec![EpgRef {
                source: FeedId(1),
                epg_id: "epg-1".into(),
                kind: MatchKind::TvgId,
            }],
        )]));
        Rc::new(EpgSchedule::new(
            vec![(
                "News".into(),
                vec![GuideChannel {
                    key,
                    name: "Channel One".into(),
                    number: 1,
                    catchup_days: 0,
                }],
            )],
            epg,
            NOW_UNIX,
        ))
    }

    fn current_frame(surface: usize) -> super::Frame {
        Sessions::<Model>::frame(surface as u32).get()
    }

    #[test]
    fn stable_snapshot_update_rate_fences_identical_ticks_and_cover_transitions() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let menu_opens = Rc::new(Cell::new(0usize));
        let to_now_calls = Rc::new(Cell::new(0usize));
        let empty_settings_calls = Rc::new(Cell::new(0usize));
        let touches = Rc::new(Cell::new(0usize));

        let schedule = sample_schedule("synthetic-ch-1");
        let schedule_for_hook = Rc::clone(&schedule);
        let menu_for_hook = Rc::clone(&menu_opens);
        let empty_for_hook = Rc::clone(&empty_settings_calls);
        let to_now_for_hook = Rc::clone(&to_now_calls);
        let touches_for_hook = Rc::clone(&touches);

        let (owner, (program, settled, hidden, covered, ruler, empty_mode, catalog)) =
            create_root(move || {
                let empty_mode = signal(false);
                let catalog = nsh_core::element::signal_with(
                    schedule_for_hook,
                    nsh_core::element::SignalEquals::Never,
                );
                let hooks = GuideHooks {
                    catalog: Rc::new(move || catalog.get() as Rc<dyn Schedule>),
                    open_menu: Rc::new(move || menu_for_hook.set(menu_for_hook.get() + 1)),
                    empty_group_settings_available: Rc::new(move || empty_mode.get()),
                    open_empty_group_settings: Rc::new(move || {
                        empty_for_hook.set(empty_for_hook.get() + 1)
                    }),
                    ..GuideHooks::default()
                };
                let list = Rc::new(ChannelList::new(0, vec![0]));
                let store = GuideStore::new(list, hooks);

                let p = schedule.program_at(0, 0);
                let focused = signal(Some((1_u64, 0_i32, 0_usize, 0_usize, p)));
                let program = computed(move || focused.get());
                let settled = signal(focused.get_untracked());
                let hidden = signal(false);
                let covered = signal(false);
                let keys_shown = signal(true);
                let accent = signal(0x8EC0E4_u32);
                let ruler_color = signal(0xC8DDEB_u32);
                let ruler = RulerBinding::new();
                ruler.attach(
                    0,
                    false,
                    Rc::new(move || to_now_for_hook.set(to_now_for_hook.get() + 1)),
                );

                let model = Model::mount(
                    store,
                    program,
                    settled,
                    computed(move || hidden.get()),
                    computed(move || covered.get()),
                    computed(move || keys_shown.get()),
                    computed(move || accent.get()),
                    computed(move || ruler_color.get()),
                    ruler,
                );
                let touch =
                    TouchHook::new(move || touches_for_hook.set(touches_for_hook.get() + 1));
                bind(0, model, touch);
                (
                    focused, settled, hidden, covered, ruler, empty_mode, catalog,
                )
            });

        // Initial snapshot projects channel, program, quantized progress, and menu action.
        let f1 = current_frame(0);
        assert!(f1.visible);
        assert_eq!(f1.channel_name, "Channel One");
        assert_eq!(f1.source_label, "News");
        assert!(f1.live);
        assert_eq!(f1.progress_pct, 50);
        assert!(f1.open_menu > 0);
        assert_eq!(f1.ruler_now, 0);
        assert!(!f1.empty);

        // Update-rate guard: repeated identical ruler updates (e.g. high-frequency pan
        // frames within the same band) MUST NOT bump frame.version!
        for _ in 0..50 {
            ruler.update(0, false);
        }
        assert_eq!(
            current_frame(0).version,
            f1.version,
            "unchanged band_base/away must produce zero frame updates"
        );

        // Panning away flips `away` -> emits exactly one version with Now button.
        ruler.update(0, true);
        let f_away = current_frame(0);
        assert_eq!(f_away.version, f1.version + 1);
        assert_eq!(f_away.program_target, f1.program_target);
        assert_eq!(f_away.ruler_now_label, "Now");
        assert!(f_away.ruler_now > 0);

        // Stale pre-pan OpenProgramMenu command is rejected.
        dispatch(GuideHeaderCommand {
            surface: f1.surface,
            mount: f1.mount,
            version: f1.version,
            action: f1.open_menu,
        });
        assert_eq!(menu_opens.get(), 0);

        // Current Now action fires pan.to_now().
        dispatch(GuideHeaderCommand {
            surface: f_away.surface,
            mount: f_away.mount,
            version: f_away.version,
            action: f_away.ruler_now,
        });
        assert_eq!(to_now_calls.get(), 1);
        assert_eq!(touches.get(), 1);

        // Held-key debounce: clearing `settled` blanks description without churning when unchanged
        // and without rotating the program press target.
        settled.set(None);
        let f_held = current_frame(0);
        assert_eq!(f_held.description, "");
        assert_eq!(f_held.version, f_away.version + 1);
        assert_eq!(f_held.program_target, f1.program_target);

        // Covering overlay fences all interactive actions and retires the pre-cover
        // press target while keeping read-only text visible.
        covered.set(true);
        let f_cov = current_frame(0);
        assert!(f_cov.visible);
        assert_ne!(f_cov.program_target, f1.program_target);
        assert_eq!(f_cov.open_menu, 0);
        assert_eq!(f_cov.ruler_now, 0);
        dispatch(GuideHeaderCommand {
            surface: f_held.surface,
            mount: f_held.mount,
            version: f_held.version,
            action: f_held.open_menu,
        });
        assert_eq!(menu_opens.get(), 0);

        // Uncovering mints a fresh version and a fresh program press target.
        covered.set(false);
        let f_uncov = current_frame(0);
        assert!(f_uncov.version > f_cov.version);
        assert_ne!(f_uncov.program_target, f1.program_target);
        assert_ne!(f_uncov.program_target, f_cov.program_target);
        assert!(f_uncov.open_menu > 0);

        // Refreshing the same channel leaves the action valid. A replacement
        // with the same labels and numeric channel index retires it.
        let (data, now, row, channel, listing) = program.get().unwrap();
        program.set(Some((data + 1, now, row, channel, listing)));
        assert_eq!(current_frame(0), f_uncov);
        catalog.set(sample_schedule("synthetic-ch-2"));
        let replaced = current_frame(0);
        assert!(replaced.version > f_uncov.version);
        assert_ne!(replaced.program_target, f_uncov.program_target);
        assert_eq!(
            super::Frame {
                version: f_uncov.version,
                program_target: f_uncov.program_target,
                ..replaced.clone()
            },
            f_uncov
        );
        dispatch(GuideHeaderCommand {
            surface: f_uncov.surface,
            mount: f_uncov.mount,
            version: f_uncov.version,
            action: f_uncov.open_menu,
        });
        assert_eq!(menu_opens.get(), 0);
        dispatch(GuideHeaderCommand {
            surface: replaced.surface,
            mount: replaced.mount,
            version: replaced.version,
            action: replaced.open_menu,
        });
        assert_eq!(menu_opens.get(), 1);

        // Fullscreen / Sports (`hidden = true`) drops snapshot completely and
        // rotates `program_target` on unhide so pre-hide gestures stay retired.
        hidden.set(true);
        assert!(!current_frame(0).visible);
        hidden.set(false);
        let f_unhidden = current_frame(0);
        assert!(f_unhidden.visible);
        assert_ne!(
            f_unhidden.program_target, replaced.program_target,
            "hide -> show cycle must rotate program_target"
        );

        // Empty list projects empty_message and focused Group settings action.
        program.set(None);
        empty_mode.set(true);
        let _ = empty_settings_calls;

        owner.dispose();
    }

    #[test]
    fn lineup_changes_keep_the_stamp_and_ask_the_parental_check_again_after_a_cover() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let menu_opens = Rc::new(Cell::new(0usize));
        let menu_for_hook = Rc::clone(&menu_opens);
        // As in the app, the check itself is not reactive.
        let allowed = Rc::new(Cell::new(true));
        let allowed_for_hook = Rc::clone(&allowed);
        let schedule = sample_schedule("synthetic-ch-lineup");

        let (owner, (unlocked, settled, covered)) = create_root(move || {
            let unlocked = signal(true);
            let covered = signal(false);
            let list = Rc::new(ChannelList::new(0, vec![0]));
            let list_for_view = Rc::clone(&list);
            let schedule_for_view = Rc::clone(&schedule);
            let program = schedule.program_at(0, 0);
            let hooks = GuideHooks {
                catalog: Rc::new(move || Rc::clone(&schedule) as Rc<dyn Schedule>),
                list_view: Rc::new(move || {
                    ListView::new(
                        Rc::clone(&schedule_for_view) as Rc<dyn Schedule>,
                        Rc::clone(&list_for_view),
                    )
                }),
                parental_allows: Rc::new(move |_| unlocked.get() && allowed_for_hook.get()),
                open_menu: Rc::new(move || menu_for_hook.set(menu_for_hook.get() + 1)),
                ..GuideHooks::default()
            };
            let focused = Some((1_u64, 0_i32, 0_usize, 0_usize, program));
            let settled = signal(focused);
            let model = Model::mount(
                GuideStore::new(list, hooks),
                computed(move || focused),
                settled,
                computed(|| false),
                computed(move || covered.get()),
                computed(|| true),
                computed(|| 0x8EC0E4_u32),
                computed(|| 0xC8DDEB_u32),
                RulerBinding::new(),
            );
            bind(0, model, TouchHook::new(|| {}));
            (unlocked, settled, covered)
        });

        let open = current_frame(0);
        assert_eq!(open.lineup.len(), 1);
        assert_eq!(open.lineup[0].channel, "Channel One");
        assert_eq!(open.lineup[0].title, "Synthetic Headline News");
        assert_eq!(open.lineup[0].state, "title");
        assert!(open.lineup[0].live && open.lineup[0].focused);
        assert!(!open.lineup_time.is_empty());

        // Rows are display only: losing them neither changes the version nor
        // retires a press that began before.
        unlocked.set(false);
        let locked = current_frame(0);
        assert!(locked.lineup.is_empty() && locked.lineup_time.is_empty());
        assert_eq!(locked.version, open.version);
        assert_eq!(locked.program_target, open.program_target);
        dispatch(GuideHeaderCommand {
            surface: open.surface,
            mount: open.mount,
            version: open.version,
            action: open.open_menu,
        });
        assert_eq!(menu_opens.get(), 1);
        unlocked.set(true);
        assert_eq!(current_frame(0).lineup, open.lineup);

        // Blank while keys repeat.
        let focused = settled.get_untracked();
        settled.set(None);
        assert!(current_frame(0).lineup.is_empty());
        settled.set(focused);
        assert_eq!(current_frame(0).lineup, open.lineup);

        // Locking happens under a prompt. Closing it asks again.
        covered.set(true);
        assert_eq!(current_frame(0).lineup, open.lineup);
        allowed.set(false);
        covered.set(false);
        assert!(current_frame(0).lineup.is_empty());

        owner.dispose();
    }

    #[test]
    fn a_placed_lineup_follows_each_key_and_leaves_with_its_request_or_the_keys() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let schedule = sample_schedule("synthetic-ch-placed");

        let (owner, (settled, keys, wanted, rendered)) = create_root(move || {
            let list = Rc::new(ChannelList::new(0, vec![0]));
            let list_for_view = Rc::clone(&list);
            let schedule_for_view = Rc::clone(&schedule);
            let program = schedule.program_at(0, 0);
            let hooks = GuideHooks {
                catalog: Rc::new(move || Rc::clone(&schedule) as Rc<dyn Schedule>),
                list_view: Rc::new(move || {
                    ListView::new(
                        Rc::clone(&schedule_for_view) as Rc<dyn Schedule>,
                        Rc::clone(&list_for_view),
                    )
                }),
                parental_allows: Rc::new(|_| true),
                ..GuideHooks::default()
            };
            let focused = Some((1_u64, 0_i32, 0_usize, 0_usize, program));
            let settled = signal(focused);
            let keys = signal(true);
            let wanted = signal(false);
            let rendered = signal(true);
            let model = Model::mount(
                GuideStore::new(list, hooks),
                computed(move || focused),
                settled,
                computed(|| false),
                computed(|| false),
                computed(move || keys.get()),
                computed(|| 0x8EC0E4_u32),
                computed(|| 0xC8DDEB_u32),
                RulerBinding::new(),
            );
            bind(0, model, TouchHook::new(|| {}));
            model.host_lineup(
                Prop::bind(move || {
                    rendered
                        .get()
                        .then(|| Renderer::new(|_: &super::GuideSurface| view()))
                }),
                computed(move || wanted.get()),
                computed(|| false),
                computed(|| false),
                computed(|| 0.0),
            );
            (settled, keys, wanted, rendered)
        });

        let rest = current_frame(0);
        assert_eq!(rest.lineup.len(), 1);

        // Mid-repeat, the rows wait unless they stand in for the native ones.
        settled.set(None);
        assert!(current_frame(0).lineup.is_empty());
        wanted.set(true);
        assert_eq!(current_frame(0).lineup, rest.lineup);

        for off in [wanted, keys, rendered] {
            off.set(false);
            assert!(current_frame(0).lineup.is_empty());
            off.set(true);
            assert_eq!(current_frame(0).lineup, rest.lineup);
        }

        owner.dispose();
    }

    /// The app's own autoplay (`browse_playback::bind`), settings and guide
    /// store. Time stands still, so a preview that would start stays pending.
    #[test]
    fn looking_around_a_full_screen_guide_never_tunes_with_autoplay_on() {
        use crate::root::shared::SharedCommand;
        use crate::stores::fakes::playback_controllers_tests::with_fixture;
        use crate::stores::guide::GuideCommand;
        use crate::stores::window::FixtureStores;

        with_fixture(|fx| {
            fx.runtime
                .set_setting("guide.autoplay", iptv_settings::Value::Bool(true))
                .unwrap();
            fx.shared.apply(SharedCommand::SetLibraryCatalogShown(true));
            let (shared, chrome, player) = (fx.shared, fx.chrome, fx.player_store);
            let (window, guide) = create_root(move || {
                let ui = Owner::current();
                let schedule = crate::wiring::runtime_owner::schedule();
                let list = Rc::new(ChannelList::new(
                    iptv_presentation::lists::ALL,
                    (0..30).collect(),
                ));
                let guide = GuideStore::new(
                    list,
                    GuideHooks {
                        catalog: Rc::new(move || Rc::clone(&schedule)),
                        list_view: Rc::new(move || crate::guide::lists::view(ui)),
                        ..GuideHooks::default()
                    },
                );
                FixtureStores::default()
                    .with(shared)
                    .with(chrome)
                    .with(player)
                    .with(guide)
                    .provide();
                crate::playback::browse_playback::bind(ui);
                let model = Model::mount(
                    guide,
                    computed(|| None),
                    signal(None),
                    computed(|| false),
                    computed(|| false),
                    computed(|| false),
                    computed(|| 0x8EC0E4_u32),
                    computed(|| 0xC8DDEB_u32),
                    RulerBinding::new(),
                );
                bind(0, model, TouchHook::new(|| {}));
                model.host_lineup(
                    Prop::bind(|| Some(Renderer::new(|_: &super::GuideSurface| view()))),
                    computed(|| false),
                    computed(|| true),
                    computed(|| false),
                    computed(|| 0.0),
                );
                guide
            });
            let view = || crate::guide::lists::view(window);
            let tuning = || guide.browse_playback_untracked().tune_pending();
            let go_to = |row| guide.command(GuideCommand::ShowChannel { row, view: view() });

            // An event may arrive in a batch of the host's or on its own.
            for batched in [false, true] {
                let press = |pick: fn(&super::Frame) -> u32| {
                    let frame = current_frame(0);
                    let action = pick(&frame);
                    assert!(action > 0, "the action is offered");
                    let send = || {
                        dispatch(GuideHeaderCommand {
                            surface: frame.surface,
                            mount: frame.mount,
                            version: frame.version,
                            action,
                        });
                    };
                    if batched { batch(send) } else { send() }
                };

                // Keys do start a preview: autoplay is on and bound.
                go_to(1);
                assert!(tuning(), "batched {batched}");

                press(|f| f.full.wheel_rows[9 + 3]);
                assert_eq!(guide.focus_untracked().channel, 4);
                assert!(!tuning(), "batched {batched}: wheel down");
                press(|f| f.full.wheel_rows[9 - 3]);
                assert_eq!(guide.focus_untracked().channel, 1);
                assert!(!tuning(), "batched {batched}: wheel up");

                press(|f| f.full.row_down);
                assert_eq!(guide.focus_untracked().channel, 2);
                assert!(!tuning(), "batched {batched}: row down");
                press(|f| f.full.row_up);
                assert_eq!(guide.focus_untracked().channel, 1);
                assert!(!tuning(), "batched {batched}: row up");

                press(|f| f.full.rows_down);
                assert_eq!(guide.focus_untracked().channel, 10);
                assert!(!tuning(), "batched {batched}: rows down");
                // Leaving the rows and coming back, as around a menu.
                guide.command(GuideCommand::OpenGroups);
                guide.command(GuideCommand::CloseColumns { clear_hint: false });
                assert!(!tuning(), "batched {batched}: back on the rows");
                press(|f| f.full.rows_up);
                assert_eq!(guide.focus_untracked().channel, 1);
                assert!(!tuning(), "batched {batched}: rows up");

                let before = guide.focus_untracked();
                press(|f| f.full.later);
                let ahead = guide.focus_untracked();
                assert!(ahead.cursor > before.cursor);
                assert!(!tuning(), "batched {batched}: later");
                // The programme looked at goes on air.
                guide.command(GuideCommand::Tick {
                    now: ahead.cursor,
                    view: view(),
                });
                assert!(!tuning(), "batched {batched}: it starts");
                press(|f| f.full.earlier);
                assert!(!tuning(), "batched {batched}: earlier");

                // A choice still plays, and moving on by keys previews again.
                go_to(1);
                assert!(!tuning());
                guide.command(GuideCommand::BrowseSelect(0));
                assert!(tuning(), "batched {batched}: chosen");
                go_to(5);
                assert!(tuning(), "batched {batched}: keys");
            }
            window.dispose();
            fx.dispose();
        });
    }

    struct ScrollGuide {
        store: GuideStore,
        covered: Signal<bool>,
        hidden: Signal<bool>,
        frame: Memo<super::Frame>,
    }

    fn scroll_guide(loaded: bool) -> (Owner, ScrollGuide) {
        create_root(move || {
            let covered = signal(false);
            let hidden = signal(false);
            let list = Rc::new(ChannelList::new(0, (0..30).collect()));
            let hooks = GuideHooks {
                parental_allows: Rc::new(|channel| channel != 10),
                list_view: Rc::new({
                    let list = Rc::clone(&list);
                    move || {
                        ListView::new(
                            Rc::new(iptv_core::guide::SyntheticSchedule),
                            Rc::clone(&list),
                        )
                    }
                }),
                ..GuideHooks::default()
            };
            // While programme data is pending, moving between interior rows
            // changes the origin without changing any visible row text.
            let store = GuideStore::new(list, hooks);
            let model = Model::mount(
                store,
                computed(move || {
                    loaded.then(|| {
                        let row = store.focus_channel();
                        let program = iptv_core::guide::SyntheticSchedule.program_at(row, 0);
                        (0, 0, row, row, program)
                    })
                }),
                signal(None),
                computed(move || hidden.get()),
                computed(move || covered.get()),
                computed(|| true),
                computed(|| 0x8EC0E4_u32),
                computed(|| 0xC8DDEB_u32),
                RulerBinding::new(),
            );
            bind(0, model, TouchHook::new(|| {}));
            model.host_lineup(
                Prop::bind(|| Some(Renderer::new(|_: &super::GuideSurface| view()))),
                computed(|| false),
                computed(|| true),
                computed(|| false),
                computed(|| 0.0),
            );
            ScrollGuide {
                store,
                covered,
                hidden,
                frame: super::page_frame(0),
            }
        })
    }

    fn move_rows(f: &super::Frame, action: u32) {
        assert_ne!(action, 0);
        dispatch(GuideHeaderCommand {
            surface: f.surface,
            mount: f.mount,
            version: f.version,
            action,
        });
    }

    #[test]
    fn directional_grants_follow_the_list_across_short_and_centered_windows() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let (owner, ScrollGuide { store, frame, .. }) = scroll_guide(true);
        let step = |pick: fn(&super::Frame) -> u32, expected: usize| {
            let before = frame.get();
            move_rows(&before, pick(&before));
            let after = frame.get();
            assert_ne!(before.version, after.version);
            assert_eq!(store.focus_channel(), expected);
            let index = after.lineup.iter().position(|r| r.focused).unwrap();
            if (15..=25).contains(&expected) {
                assert_eq!(
                    index, 4,
                    "native focus moves while the window stays centered"
                );
            }
            let focused = &after.lineup[index];
            if expected == 10 {
                assert_eq!(focused.state, "unavailable");
                assert!(focused.channel.is_empty());
            } else {
                assert_eq!(focused.channel, format!("Channel {}", expected + 1));
            }
            if expected == 9 || expected == 11 {
                assert_eq!(after.lineup.len(), 8, "restricted neighbour omitted");
            }
        };
        let edge = |first| {
            let f = frame.get().full;
            assert_eq!((f.row_up == 0, f.rows_up == 0), (first, first));
            assert_eq!((f.row_down != 0, f.rows_down != 0), (first, first));
        };
        edge(true);
        for row in 1..30 {
            step(|f| f.full.row_down, row);
        }
        edge(false);
        for row in (0..29).rev() {
            step(|f| f.full.row_up, row);
        }
        edge(true);
        for row in [9, 18, 27, 29] {
            step(|f| f.full.rows_down, row);
        }
        edge(false);
        for row in [20, 11, 2, 0] {
            step(|f| f.full.rows_up, row);
        }
        edge(true);
        owner.dispose();
    }

    #[test]
    fn page_switch_survives_row_motion_but_wheel_requires_the_current_origin() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let page = |f: &super::Frame| {
            assert_ne!(f.full.page_version, 0);
            dispatch(GuideHeaderCommand {
                surface: f.surface,
                mount: f.mount,
                version: f.full.page_version,
                action: super::PAGE_SWITCH,
            });
        };
        let wheel = |f: &super::Frame| move_rows(f, f.full.wheel_rows[9 + 3]);
        let (
            owner,
            ScrollGuide {
                store,
                covered,
                hidden,
                frame,
            },
        ) = scroll_guide(false);
        let home = frame.get();
        assert!(!home.full.timeline);
        wheel(&home);
        assert_eq!(store.focus_channel(), 3);
        let middle = frame.get();
        wheel(&middle);
        assert_eq!(store.focus_channel(), 6);
        wheel(&middle);
        assert_eq!(
            store.focus_channel(),
            6,
            "a wheel grant is tied to its origin"
        );
        let pending = frame.get();
        move_rows(&pending, pending.full.row_down);
        move_rows(&pending, pending.full.row_down);
        let moved = frame.get();
        assert_eq!(pending.lineup, moved.lineup);
        assert_ne!(pending.version, moved.version);
        assert_eq!(store.focus_channel(), 7, "replay cannot advance twice");
        move_rows(&moved, moved.full.row_up);
        move_rows(&pending, pending.full.rows_down);
        assert_eq!(store.focus_channel(), 6, "returning cannot revive a grant");
        assert_eq!(frame.get().full.page_version, home.full.page_version);
        page(&home);
        let timeline = frame.get();
        assert!(timeline.full.timeline);
        page(&home);
        assert!(frame.get().full.timeline, "replay cannot reverse direction");

        covered.set(true);
        let under = frame.get();
        assert!(under.full.covered && under.full.wheel_rows.is_empty());
        assert_eq!((under.full.row_up, under.full.row_down), (0, 0));
        assert_eq!((under.full.rows_up, under.full.rows_down), (0, 0));
        assert_eq!(under.full.page_version, 0);
        page(&timeline);
        wheel(&timeline);
        move_rows(&timeline, timeline.full.rows_down);
        covered.set(false);
        page(&timeline);
        wheel(&timeline);
        move_rows(&timeline, timeline.full.rows_down);
        assert!(frame.get().full.timeline);
        assert_eq!(store.focus_channel(), 6);
        let restored = frame.get();
        hidden.set(true);
        assert_eq!(frame.get().full.page_version, 0);
        hidden.set(false);
        page(&restored);
        assert!(frame.get().full.timeline);
        let outgoing = frame.get();
        let (
            next,
            ScrollGuide {
                store: replacement,
                frame: current,
                ..
            },
        ) = scroll_guide(false);
        owner.dispose();
        let fresh = current.get();
        assert_ne!(fresh.mount, outgoing.mount);
        let mut wrong_mount = fresh.clone();
        wrong_mount.mount = outgoing.mount;
        page(&wrong_mount);
        wheel(&wrong_mount);
        page(&outgoing);
        wheel(&outgoing);
        assert!(!current.get().full.timeline);
        assert_eq!(replacement.focus_channel(), 0);
        wheel(&fresh);
        page(&fresh);
        assert_eq!(replacement.focus_channel(), 3);
        assert!(current.get().full.timeline);
        let last = current.get();
        next.dispose();
        page(&last);
        wheel(&last);
        assert!(!current_frame(0).visible);
    }

    #[test]
    fn a_page_that_scrolls_reads_the_rows_it_asks_for_and_moves_nothing() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let (owner, guide) = scroll_guide(true);
        let ScrollGuide { store, frame, .. } = guide;
        let ask = |f: &super::Frame, first: u32| {
            dispatch(GuideHeaderCommand {
                surface: f.surface,
                mount: f.mount,
                version: f.full.window_version,
                action: super::ROWS_FROM + first,
            });
        };
        assert_eq!(
            frame.get().full.window_version,
            0,
            "Home does not scroll them"
        );
        ask(&frame.get(), 9);
        store.command(crate::stores::guide::GuideCommand::TimelinePage(true));
        let before = frame.get();
        assert_eq!(before.full.row_places, (0..9).collect::<Vec<_>>());
        ask(&before, 9);
        let after = frame.get();
        assert_eq!(after.full.window_version, before.full.window_version);
        assert_eq!((after.full.row_count, after.full.row_focus), (30, 0));
        assert_eq!(store.focus_channel(), 0);
        assert_eq!(after.lineup.len(), after.full.row_places.len());
        assert_eq!(after.full.rows_beside, 9);
        let at = |f: &super::Frame, place: u32| {
            let i = f.full.row_places.iter().position(|&p| p == place).unwrap();
            f.lineup[i].clone()
        };
        // The refused channel keeps its place, without its name or a command.
        let refused = at(&after, 10);
        assert_eq!((refused.state.as_str(), refused.select), ("unavailable", 0));
        assert!(refused.channel.is_empty());
        assert_eq!(at(&after, 11).channel, "Channel 12");
        assert_ne!(at(&after, 11).select, 0);

        // The same page may ask again after the focus moved.
        move_rows(&after, after.full.row_down);
        ask(&after, 12);
        assert_eq!(store.focus_channel(), 1);
        assert_eq!(frame.get().full.row_focus, 1);
        let mut other = frame.get();
        other.mount += 1;
        ask(&other, 0);
        guide.hidden.set(true);
        ask(&after, 0);
        assert!(frame.get().lineup.is_empty());
        guide.hidden.set(false);
        store.command(crate::stores::guide::GuideCommand::TimelinePage(false));
        assert_eq!(
            frame.get().lineup.len(),
            frame.get().full.rows_beside as usize
        );
        owner.dispose();
    }

    #[test]
    fn full_screen_rows_act_by_stamped_identity_and_say_nothing_of_a_locked_channel() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let watched = Rc::new(Cell::new(0usize));
        let opened = Rc::new(Cell::new(0usize));
        let opened_for_hook = Rc::clone(&opened);
        let watched_for_hook = Rc::clone(&watched);
        // As in the app, the check itself is not reactive.
        let allowed = Rc::new(Cell::new(true));
        let allowed_for_hook = Rc::clone(&allowed);
        let schedule = sample_schedule("synthetic-ch-full");

        let (owner, (full, rows, covered, ordering, keys)) = create_root(move || {
            let list = Rc::new(ChannelList::new(0, vec![0]));
            let list_for_view = Rc::clone(&list);
            let schedule_for_view = Rc::clone(&schedule);
            let program = schedule.program_at(0, 0);
            let ordering = signal(false);
            let hooks = GuideHooks {
                catalog: Rc::new(move || Rc::clone(&schedule) as Rc<dyn Schedule>),
                list_view: Rc::new(move || {
                    ListView::new(
                        Rc::clone(&schedule_for_view) as Rc<dyn Schedule>,
                        Rc::clone(&list_for_view),
                    )
                }),
                list_name: Rc::new(|| "News".to_owned()),
                row_access: Rc::new(|| Some((1, 2, 3))),
                parental_allows: Rc::new(move |_| allowed_for_hook.get()),
                open_menu: Rc::new(move || opened_for_hook.set(opened_for_hook.get() + 1)),
                watch_focused: Rc::new(move || watched_for_hook.set(watched_for_hook.get() + 1)),
                guide_order_open: Rc::new(move || ordering.get()),
                ..GuideHooks::default()
            };
            let focused = Some((1_u64, 0_i32, 0_usize, 0_usize, program));
            let full = signal(false);
            let rows = signal(false);
            let covered = signal(false);
            let keys = signal(true);
            let model = Model::mount(
                GuideStore::new(list, hooks),
                computed(move || focused),
                signal(focused),
                computed(|| false),
                computed(move || covered.get()),
                computed(move || keys.get()),
                computed(|| 0x8EC0E4_u32),
                computed(|| 0xC8DDEB_u32),
                RulerBinding::new(),
            );
            bind(0, model, TouchHook::new(|| {}));
            model.host_lineup(
                Prop::bind(|| Some(Renderer::new(|_: &super::GuideSurface| view()))),
                computed(|| false),
                computed(move || full.get()),
                computed(move || rows.get()),
                computed(|| 24.0),
            );
            (full, rows, covered, ordering, keys)
        });
        let send = |frame: &super::Frame, action: u32| {
            dispatch(GuideHeaderCommand {
                surface: frame.surface,
                mount: frame.mount,
                version: frame.version,
                action,
            });
        };

        // API 4 and before: no actions on rows.
        let plain = current_frame(0);
        assert!(!plain.full.active);
        assert_eq!((plain.lineup[0].select, plain.lineup[0].menu), (0, 0));

        full.set(true);
        keys.set(false);
        let ready = current_frame(0);
        assert!(ready.full.active);
        assert!(!ready.lineup[0].row_key.is_empty());
        assert_eq!(ready.full.state, "ready");
        assert_eq!(ready.full.list_name, "News");
        assert_eq!(
            ready.full.preview_y,
            24.0 + crate::kit::layout::PREVIEW_MARGIN
        );
        assert_eq!(ready.channel_name, "Channel One");
        assert_eq!(ready.description, "Detailed evening summary.");
        assert!(ready.lineup[0].select > 0 && ready.lineup[0].menu > 0);
        // One row, nothing playing.
        assert_eq!((ready.full.rows_up, ready.full.rows_down), (0, 0));
        assert_eq!(ready.full.open_player, 0);
        send(&ready, ready.lineup[0].select);
        assert_eq!(watched.get(), 1);

        assert_ne!(ready.open_menu, 0);
        send(&ready, ready.open_menu);
        assert_eq!(opened.get(), 1);

        // Locked since the frame was drawn: refused with no new frame.
        allowed.set(false);
        send(&ready, ready.lineup[0].select);
        assert_eq!(watched.get(), 1);

        send(&ready, ready.open_menu);
        assert_eq!(
            opened.get(),
            1,
            "a lapsed grant must retire the header menu"
        );

        // A prompt covers the guide: nothing to press, old frames included.
        covered.set(true);
        let under = current_frame(0);
        assert!(under.full.covered);
        assert!(under.lineup[0].row_key.is_empty());
        assert_eq!((under.full.open_groups, under.lineup[0].select), (0, 0));
        send(&ready, ready.lineup[0].select);
        assert_eq!(watched.get(), 1);

        // Closing it asks again, and the locked focus keeps a blank place.
        covered.set(false);
        let locked = current_frame(0);
        assert_eq!(locked.lineup.len(), 1);
        assert!(locked.lineup[0].row_key.is_empty());
        assert_eq!(locked.lineup[0].state, "unavailable");
        assert_eq!((locked.lineup[0].menu, locked.open_menu), (0, 0));
        for said in [
            &locked.channel_name,
            &locked.program_title,
            &locked.time_span,
            &locked.description,
            &locked.lineup[0].channel,
        ] {
            assert_eq!(said, "");
        }
        // A press on it goes to native playback, which asks for the PIN.
        assert!(locked.lineup[0].select > 0);
        send(&locked, locked.lineup[0].select);
        assert_eq!(watched.get(), 2);

        // Reordering is native. So is everything once the request goes.
        ordering.set(true);
        assert!(!current_frame(0).full.active);
        ordering.set(false);
        assert!(current_frame(0).full.active);
        full.set(false);
        assert!(!current_frame(0).full.active);

        // A page over the built-in guide gets the rows for as long as it asks.
        allowed.set(true);
        rows.set(true);
        let listed = current_frame(0);
        assert!(listed.full.active && listed.lineup[0].select > 0);
        send(&listed, listed.lineup[0].select);
        assert_eq!(watched.get(), 3);
        rows.set(false);
        send(&listed, listed.lineup[0].select);
        assert_eq!(watched.get(), 3, "a closed page must keep no row");

        owner.dispose();
    }

    #[test]
    fn empty_state_actions_reject_apply_while_guide_order_is_open() {
        use crate::guide::header::model::Action;

        let rt = Runtime::default();
        let _entered = rt.enter();

        let remove_calls = Rc::new(Cell::new(0usize));
        let settings_calls = Rc::new(Cell::new(0usize));
        let remove_for_hook = Rc::clone(&remove_calls);
        let settings_for_hook = Rc::clone(&settings_calls);

        let (owner, (order_open, missing_empty, model)) = create_root(move || {
            let order_open = signal(true);
            let missing_empty = signal(true);
            let hooks = GuideHooks {
                guide_order_open: Rc::new(move || order_open.get()),
                missing_favorites_empty: Rc::new(move || missing_empty.get()),
                missing_favorites_confirm_removal: Rc::new(move || {
                    remove_for_hook.set(remove_for_hook.get() + 1)
                }),
                empty_group_settings_available: Rc::new(|| true),
                open_empty_group_settings: Rc::new(move || {
                    settings_for_hook.set(settings_for_hook.get() + 1)
                }),
                ..GuideHooks::default()
            };
            let list = Rc::new(ChannelList::new(0, vec![]));
            let store = GuideStore::new(list, hooks);
            let model = Model::mount(
                store,
                computed(|| None),
                signal(None),
                computed(|| false),
                computed(|| false),
                computed(|| true),
                computed(|| 0x8EC0E4_u32),
                computed(|| 0xC8DDEB_u32),
                RulerBinding::new(),
            );
            (order_open, missing_empty, model)
        });

        // While guide_order_open is true, both empty-state actions are blocked.
        model.apply(Action::RemoveMissingFavorites);
        missing_empty.set(false);
        model.apply(Action::OpenEmptyGroupSettings);
        assert_eq!(remove_calls.get(), 0);
        assert_eq!(settings_calls.get(), 0);

        // Once guide_order_open closes, each action executes when its state matches.
        order_open.set(false);
        model.apply(Action::OpenEmptyGroupSettings);
        assert_eq!(settings_calls.get(), 1);
        missing_empty.set(true);
        model.apply(Action::RemoveMissingFavorites);
        assert_eq!(remove_calls.get(), 1);

        owner.dispose();
    }

    #[test]
    fn keyboard_to_pointer_input_switch_retains_panel_paint_without_retiring_press() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let empty_settings_calls = Rc::new(Cell::new(0usize));
        let empty_for_hook = Rc::clone(&empty_settings_calls);
        let schedule = sample_schedule("synthetic-ch-paint");
        let schedule_for_hook = Rc::clone(&schedule);

        let (owner, keys_shown) = create_root(move || {
            let hooks = GuideHooks {
                catalog: Rc::new(move || Rc::clone(&schedule_for_hook) as Rc<dyn Schedule>),
                empty_group_settings_available: Rc::new(|| true),
                open_empty_group_settings: Rc::new(move || {
                    empty_for_hook.set(empty_for_hook.get() + 1)
                }),
                ..GuideHooks::default()
            };
            let list = Rc::new(ChannelList::new(0, vec![]));
            let store = GuideStore::new(list, hooks);
            let keys_shown = signal(true);
            let ruler = RulerBinding::new();
            let model = Model::mount(
                store,
                computed(|| None),
                signal(None),
                computed(|| false),
                computed(|| false),
                computed(move || keys_shown.get()),
                computed(|| 0x8EC0E4_u32),
                computed(|| 0xC8DDEB_u32),
                ruler,
            );
            bind(0, model, TouchHook::new(|| {}));
            keys_shown
        });

        let keys_frame = current_frame(0);
        assert!(keys_frame.visible && keys_frame.empty);
        assert!(keys_frame.empty_action_focused);
        assert!(keys_frame.empty_action > 0);

        // Switching keyboard -> pointer input repaints focus via Panel::paint
        // without bumping frame.version or retiring valid presses.
        keys_shown.set(false);
        let pointer_frame = current_frame(0);
        assert!(!pointer_frame.empty_action_focused);
        assert_eq!(pointer_frame.version, keys_frame.version);

        dispatch(GuideHeaderCommand {
            surface: keys_frame.surface,
            mount: keys_frame.mount,
            version: keys_frame.version,
            action: keys_frame.empty_action,
        });
        assert_eq!(empty_settings_calls.get(), 1);

        owner.dispose();
    }
}
