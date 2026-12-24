//! Passive, public copy. The owner keeps row identity, accessibility and input.
use nsh_core::prelude::*;

#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "mixed-screens", derive(JsObject))]
pub struct DisplayRow {
    pub role: String,
    pub title: String,
    pub detail: String,
    pub badge: String,
    pub focused: bool,
    pub selected: bool,
    pub disabled: bool,
    pub destructive: bool,
    pub font_size: f32,
    pub detail_size: f32,
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy)]
pub(crate) struct RowSlot(pub Prop<Option<Renderer<DisplayRow>>>);

/// A virtual row may be mounted in two windows with identical contents. Give
/// each placement its own key for as long as the native container lives.
#[cfg(feature = "mixed-screens")]
pub(crate) fn placement() -> u64 {
    #[derive(Default)]
    struct Placement(u64);
    let next = global::<Placement>();
    let id = next.with_untracked(|value| value.0);
    next.set(Placement(id.wrapping_add(1)));
    id
}

pub(crate) fn paint<E: IntoElement + 'static>(
    frame: impl Fn() -> DisplayRow + 'static,
    fallback: impl Fn() -> E + 'static,
) -> AnyElement {
    #[cfg(feature = "mixed-screens")]
    if let Some(RowSlot(slot)) = use_context::<RowSlot>() {
        let id = placement();
        let key = format!("label:{id}");
        let frame = std::rc::Rc::new(frame);
        return when(
            move || slot.get().is_some(),
            move || {
                let key = key.clone();
                let frame = frame.clone();
                dynamic(move || {
                    let render = slot.get()?;
                    Some(
                        render
                            .render(key.clone(), frame())
                            .pointer_events(PointerEvents::None),
                    )
                })
            },
        )
        .otherwise(fallback)
        .into_element();
    }
    #[cfg(not(feature = "mixed-screens"))]
    let _ = frame;
    fallback().into_element()
}

/// Mount-time paint for native hit targets. No coordinates, visibility,
/// action ownership or text from the host cross this boundary.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "mixed-screens", derive(JsObject))]
pub struct SurfaceColors {
    pub panel: u32,
    pub focus: u32,
    pub accent: u32,
    pub radius: f32,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Finish(Option<SurfaceColors>);

#[cfg(feature = "mixed-screens")]
impl From<Option<SurfaceColors>> for Finish {
    fn from(colors: Option<SurfaceColors>) -> Self {
        // Reject the set together. Native captures assume light text on
        // the panel and dark text on the focused cell.
        let lightness = |rgb: u32| (rgb >> 16) * 299 + ((rgb >> 8) & 255) * 587 + (rgb & 255) * 114;
        Self(colors.filter(|c| {
            [c.panel, c.focus, c.accent]
                .into_iter()
                .all(|v| v <= 0xffffff)
                && lightness(c.panel) <= 60_000
                && lightness(c.focus) >= 180_000
                && lightness(c.accent) >= 160_000
                && (0.0..=24.0).contains(&c.radius)
        }))
    }
}

pub(crate) fn finish() -> Finish {
    use_context::<Finish>().unwrap_or_default()
}

impl Finish {
    pub(crate) fn panel(self, fallback: u32) -> u32 {
        self.0.map_or(fallback, |c| c.panel)
    }
    pub(crate) fn focus(self, fallback: u32) -> u32 {
        self.0.map_or(fallback, |c| c.focus)
    }
    pub(crate) fn accent(self, fallback: u32) -> u32 {
        self.0.map_or(fallback, |c| c.accent)
    }
    pub(crate) fn radius(self, fallback: f32) -> f32 {
        self.0.map_or(fallback, |c| c.radius)
    }
}

#[cfg(all(test, feature = "mixed-screens"))]
mod tests {
    use super::*;

    #[test]
    fn native_surface_colors_require_a_complete_bounded_set() {
        let colors = SurfaceColors {
            panel: 0x141c27,
            focus: 0x64ebc9,
            accent: 0x64ebc9,
            radius: 16.0,
        };
        let valid = Finish::from(Some(colors));
        assert_eq!(valid.focus(0), colors.focus);
        for invalid in [
            SurfaceColors {
                panel: 0xffffff,
                ..colors
            },
            SurfaceColors {
                accent: 0,
                ..colors
            },
            SurfaceColors {
                focus: 0x1000000,
                ..colors
            },
            SurfaceColors {
                radius: f32::NAN,
                ..colors
            },
        ] {
            assert!(Finish::from(Some(invalid)).0.is_none());
        }
        assert_eq!(Finish::from(None).panel(42), 42);
    }
}
