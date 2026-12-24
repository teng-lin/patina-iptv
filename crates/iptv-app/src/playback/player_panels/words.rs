//! The player's words: waiting and failures (short, no addresses), the
//! action cards' labels and the keys' hints over the video.

use iptv_nav::Profile;
use iptv_presentation::panels::{QuickAction, Shown};

use crate::kit::i18n::tr;

/// An action card's label (ours); the favorite's shows its state.
pub(crate) fn quick_label(action: QuickAction, favorite: bool, detour: bool) -> &'static str {
    match action {
        QuickAction::Guide => tr("TV guide"),
        QuickAction::History => tr("History"),
        QuickAction::Channels => tr("Channels"),
        QuickAction::Favorite if favorite => tr("★ Favorite"),
        QuickAction::Favorite => tr("☆ Favorite"),
        QuickAction::Multiview if detour => tr("Back to multiview"),
        QuickAction::Multiview => tr("Multiview"),
        QuickAction::Controls => tr("More controls"),
    }
}

/// What the keys do over the video now, for `profile`'s keys: over the
/// card (`card_focused`: one of its actions has the focus), the strip, or
/// a replay's card alone (`seek`: the `catchup.seek_keys` choice).
pub(crate) fn hint(
    profile: Profile,
    shown: Shown,
    card_focused: bool,
    seek: Option<&str>,
) -> &'static str {
    let remote = profile == Profile::Remote;
    match (shown, card_focused) {
        (Shown::Card, false) if remote => tr("◀ ▶ actions   OK hide   Hold OK more controls"),
        (Shown::Card, false) => tr("◀ ▶ actions   Enter hide   M more controls"),
        (Shown::Card, true) if remote => tr("◀ ▶ move   OK choose   Back hide"),
        (Shown::Card, true) => tr("◀ ▶ move   Enter choose   Esc hide"),
        (Shown::Controls, _) if remote => tr("◀ ▶ move   OK choose   Menu or Back hide"),
        (Shown::Controls, _) => tr("◀ ▶ move   Enter choose   M or Esc hide"),
        (Shown::Info, _) => match seek {
            Some("left_right") if remote => tr("◀ ▶ seek (hold: faster)   OK more controls"),
            Some("left_right") => tr("◀ ▶ seek   Enter play or pause"),
            Some("down_up") if remote => tr("▼ ▲ seek (hold: faster)   OK more controls"),
            Some("down_up") => tr("▼ ▲ seek   Enter play or pause"),
            Some(_) => tr("⏪ ⏩ seek"),
            None => "",
        },
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_name_the_keys_that_act_now() {
        let r = Profile::Remote;
        assert!(hint(r, Shown::Card, false, None).contains("OK hide"));
        assert!(hint(r, Shown::Card, false, None).contains("Hold OK"));
        assert!(hint(r, Shown::Card, true, None).contains("OK choose"));
        assert!(hint(r, Shown::Controls, false, None).contains("Menu or Back"));
        let k = Profile::Keyboard;
        assert!(
            !hint(k, Shown::Card, false, None).contains("Hold"),
            "no long presses"
        );
        assert!(hint(k, Shown::Card, false, None).contains("M more controls"));
        // OK over a replay opens the play bar (docs/interaction.md).
        for keys in ["left_right", "down_up"] {
            let info = hint(r, Shown::Info, false, Some(keys));
            assert!(info.contains("OK more controls"), "{info}");
        }
        // A replay's card alone names its seek keys; nothing over the banner.
        assert!(hint(r, Shown::Info, false, Some("left_right")).starts_with("◀ ▶ seek"));
        assert!(hint(r, Shown::Info, false, Some("down_up")).starts_with("▼ ▲ seek"));
        assert_eq!(hint(r, Shown::Info, false, None), "");
        assert_eq!(hint(r, Shown::Banner, false, None), "");
        assert_eq!(
            quick_label(QuickAction::Favorite, true, false),
            "★ Favorite"
        );
    }

    #[test]
    fn a_keyboards_replay_hints_and_the_detours_card() {
        let k = Profile::Keyboard;
        let info = |seek| hint(k, Shown::Info, false, Some(seek));
        assert_eq!(info("left_right"), "◀ ▶ seek   Enter play or pause");
        assert_eq!(info("down_up"), "▼ ▲ seek   Enter play or pause");
        assert_eq!(info("transport"), "⏪ ⏩ seek");
        assert_eq!(
            hint(Profile::Remote, Shown::Info, false, Some("down_up")),
            "▼ ▲ seek (hold: faster)   OK more controls"
        );
        assert_eq!(
            quick_label(QuickAction::Multiview, false, true),
            "Back to multiview"
        );
        assert_eq!(
            quick_label(QuickAction::Multiview, false, false),
            "Multiview"
        );
    }
}
