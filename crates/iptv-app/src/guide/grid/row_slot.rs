//! Benchmark only (`mixed-pilot`, never shipped): a TSX slot that paints the
//! program cells of a guide row, to compare with the native cells.
//!
//! The native list, row identity, hit targets, accessibility and channel
//! column stay. Only the cells' boxes and titles move to the slot, so the
//! work is not done twice: a slot that also owned those would cost more.

use nsh_core::prelude::*;

/// One program as painted: its box in the row's band, and colors.
#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct GuideRowCell {
    pub left: f32,
    pub width: f32,
    pub title: String,
    pub fill: String,
    pub ink: String,
    pub opacity: f32,
}

/// The paint of one mounted row. No channel identity or command crosses.
#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct GuideRowFrame {
    pub top: f32,
    pub height: f32,
    pub radius: f32,
    pub inset: f32,
    pub font_size: f32,
    pub cells: Vec<GuideRowCell>,
}

pub(crate) type RowRenderer = Prop<Option<Renderer<GuideRowFrame>>>;

/// The renderer the benchmark host installed before the grid was built.
#[derive(Clone, Default)]
pub(crate) struct Installed(pub(crate) Option<RowRenderer>);

pub(super) type CellPaint = Memo<Option<GuideRowCell>>;

/// The cells of one row, for its slot.
#[derive(Clone, Copy)]
pub(super) struct RowSlot {
    renderer: RowRenderer,
    cells: Stored<Vec<CellPaint>>,
}

impl RowSlot {
    pub(super) fn current() -> Option<Self> {
        let renderer = global::<Installed>().with_untracked(|i| i.0)?;
        Some(Self {
            renderer,
            cells: stored(Vec::new()),
        })
    }

    pub(super) fn add(self, paint: CellPaint) {
        self.cells.with(|cells| cells.push(paint));
    }

    /// The slot over the row's (now unpainted) native cells.
    pub(super) fn view(
        self,
        at: Position,
        metrics: impl Fn() -> GuideRowFrame + 'static,
    ) -> impl IntoElement {
        let cells = self.cells.with(|cells| cells.clone());
        let frame = computed(move || GuideRowFrame {
            cells: cells.iter().filter_map(|cell| cell.get()).collect(),
            ..metrics()
        });
        dynamic(move || {
            Some(
                self.renderer
                    .get()?
                    .render(format!("guide-row:{}", at.index()), frame.get())
                    .absolute()
                    .inset_0()
                    .pointer_events(PointerEvents::None),
            )
        })
    }
}

pub(super) fn css(color: u32) -> String {
    format!("#{color:08x}")
}
