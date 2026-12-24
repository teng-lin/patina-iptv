//! Typed per-window projection and renderer host for the missing-favorites banner.
use crate::kit::{
    facts::{Kit, TouchHook},
    i18n::tr,
    scale::Scale,
};
use crate::stores::guide::GuideStore;
use nsh_core::prelude::*;

pub(crate) const ACTION_REVIEW: u32 = 1;
pub(crate) const ACTION_DISMISS: u32 = 2;

#[derive(Clone, Default, Debug, PartialEq, JsObject)]
pub struct MissingFavoritesBannerFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub visible: bool,
    pub scale: f32,
    pub text_scale: f32,
    pub summary: String,
    pub show_actions: bool,
    pub review_label: String,
    pub dismiss_label: String,
    pub review_action: u32,
    pub dismiss_action: u32,
}

impl MissingFavoritesBannerFrame {
    pub(crate) fn render_key(&self) -> String {
        format!("missing-favorites-banner:{}", self.surface)
    }
}

/// Private missing keys stay in Rust so replacing the missing set with an
/// identical visible count/playlist still bumps the revision and fences stale actions.
#[derive(Clone, PartialEq)]
pub(crate) struct Projection {
    pub(crate) keys: Vec<(i64, String)>,
    pub(crate) frame: MissingFavoritesBannerFrame,
}

impl Projection {
    pub(crate) fn allows(&self, action: u32) -> bool {
        (action == ACTION_REVIEW && self.frame.review_action == ACTION_REVIEW)
            || (action == ACTION_DISMISS && self.frame.dismiss_action == ACTION_DISMISS)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Model {
    store: GuideStore,
    back_controls: Memo<bool>,
    covered: Memo<bool>,
    scale: Memo<f32>,
    text_scale: Memo<f32>,
}

impl Model {
    pub(crate) fn new(
        store: GuideStore,
        back_controls: Memo<bool>,
        covered: Memo<bool>,
        scale: Memo<f32>,
        text_scale: Memo<f32>,
    ) -> Self {
        Self {
            store,
            back_controls,
            covered,
            scale,
            text_scale,
        }
    }

    pub(crate) fn open(self) -> bool {
        (self.store.hooks().missing_favorites_banner)().is_some()
    }

    pub(crate) fn interactive(self) -> bool {
        self.open() && !self.covered.get()
    }

    pub(crate) fn project(self) -> Projection {
        let missing = (self.store.hooks().missing_favorites_banner)().unwrap_or_default();
        let summary = (self.store.hooks().missing_favorites_summary)(&missing);
        let keys = missing.into_iter().map(|(id, key)| (id.0, key)).collect();
        let show_actions = self.back_controls.get();
        Projection {
            keys,
            frame: MissingFavoritesBannerFrame {
                visible: true,
                scale: self.scale.get(),
                text_scale: self.text_scale.get(),
                summary,
                show_actions,
                review_label: tr("Review").to_owned(),
                dismiss_label: tr("Dismiss").to_owned(),
                review_action: if show_actions { ACTION_REVIEW } else { 0 },
                dismiss_action: if show_actions { ACTION_DISMISS } else { 0 },
                ..Default::default()
            },
        }
    }

    pub(crate) fn apply(self, action: u32) {
        match action {
            ACTION_REVIEW => (self.store.hooks().missing_favorites_confirm_removal)(),
            ACTION_DISMISS => (self.store.hooks().missing_favorites_dismiss)(),
            _ => unreachable!("only projected missing-favorites actions can dispatch"),
        }
    }
}

pub(crate) type BannerRenderer = Prop<Option<Renderer<MissingFavoritesBannerFrame>>>;

#[derive(Clone, Copy)]
pub(crate) struct BannerHost {
    pub(crate) renderer: BannerRenderer,
    pub(crate) surface: usize,
    pub(crate) bind: fn(usize, Model, TouchHook) -> Memo<MissingFavoritesBannerFrame>,
    pub(crate) covered: Memo<bool>,
}

pub(crate) fn banner_view<E: IntoElement>(
    host: Option<BannerHost>,
    store: GuideStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    fallback: impl Fn() -> E + Copy + 'static,
) -> AnyElement {
    let Some(host) = host else {
        return fallback().into_element();
    };
    dynamic(move || {
        if host.renderer.get().is_none() {
            return fallback().into_element();
        }
        when(
            move || (store.hooks().missing_favorites_banner)().is_some(),
            move || {
                let frame = (host.bind)(
                    host.surface,
                    Model::new(
                        store,
                        computed(move || kit.back_controls()),
                        host.covered,
                        computed(move || size.get()),
                        computed(move || size.get() * crate::kit::scale::font_factor()),
                    ),
                    touch,
                );
                dynamic(move || {
                    let render = host.renderer.get()?;
                    let f = frame.get();
                    f.visible.then(|| render.render(f.render_key(), f))
                })
            },
        )
        .into_element()
    })
    .into_element()
}
