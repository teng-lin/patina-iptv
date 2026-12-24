//! Per-window inputs shared by mixed screens. Feature modules wire views
//! to transport without giving the transport access to stores. The app retains z-order and cover policy.
use super::mixed::MixedRootProps;
use crate::kit::facts::{Kit, TouchHook};
use nsh_core::prelude::*;

#[derive(Clone, Copy)]
pub(crate) struct ScreenHost {
    surface: usize,
    kit: Kit,
    touch: TouchHook,
}

impl ScreenHost {
    pub(crate) fn new(surface: usize, kit: Kit, touch: TouchHook) -> Self {
        Self {
            surface,
            kit,
            touch,
        }
    }

    /// Only the capability check is a snapshot. Keep each live Prop so
    /// withdrawal can switch the mounted view to its native fallback.
    fn renderers<T>(select: impl FnOnce(&MixedRootProps) -> T) -> Option<T> {
        global::<Option<MixedRootProps>>().with_untracked(|props| props.as_ref().map(select))
    }

    fn binder<M, F>(
        self,
        bind: fn(usize, M, TouchHook) -> Memo<F>,
    ) -> impl Fn(M) -> Memo<F> + Copy {
        move |model| bind(self.surface, model, self.touch)
    }
}

mod recordings;
mod vod;
pub(crate) use vod::full_library;
