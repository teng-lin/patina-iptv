//! Read-only per-window playback facts published for other features.
//!
//! The canonical [`crate::stores::player::PlaybackFacts`] type lives in [`crate::stores::player`].

#[cfg(test)]
mod tests {
    use nsh_core::prelude::*;

    use crate::Playback;
    use crate::stores::player::{PlayerStore, noop_hooks};

    #[test]
    fn can_cast_live_allows_multiview_detour_and_android_pip_but_blocks_grid_and_desktop_pip() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (owner, ()) = nsh_core::element::create_root(|| {
            let store = PlayerStore::new(
                0,
                signal(Some(1)),
                signal(Some("ch-1".to_owned())),
                signal(Some("ch-1".to_owned())),
                signal(None),
                signal(None),
                noop_hooks(),
            );
            let facts = store.facts();
            assert!(facts.can_cast_live(false, false));
            // Desktop separate PiP window blocks casting.
            assert!(!facts.can_cast_live(true, false));

            // Open multiview grid blocks casting, while a full-screen detour tile allows it.
            assert!(!facts.can_cast_live(false, true));
            let mut mv = crate::stores::multiview::State::open(
                1,
                iptv_presentation::multiview::Limits {
                    decoders: 4,
                    connections: None,
                },
            );
            assert!(mv.detour().is_none());
            mv.tap(0, |_| false);
            let full = match mv.dialog() {
                Some(iptv_presentation::multiview::Dialog::Options { items, .. }) => items
                    .iter()
                    .position(|a| *a == iptv_presentation::multiview::TileAction::FullScreen),
                _ => None,
            }
            .expect("FullScreen tile option");
            assert_eq!(
                mv.choose(full),
                iptv_presentation::multiview::Outcome::FullScreen
            );
            assert!(mv.detour().is_some());
            assert!(facts.can_cast_live(false, mv.detour().is_none()));
            assert_eq!(store.playback_untracked(), Playback::Live);
        });
        owner.dispose();
    }
}
