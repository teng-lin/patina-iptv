//! A desktop keyboard's own guide keys (`iptv_nav::Profile::Keyboard`
//! binds them; a remote never sends them): Home back to now, Shift + Left
//! and Right an hour, Ctrl (Cmd) + Left and Right a day, Tab the groups.

use iptv_nav::Action;
use iptv_presentation::guide::moves::{DAY, HOUR};

use crate::stores::guide::{GuideCommand, GuideStore};

pub(crate) fn apply(store: GuideStore, action: Action) {
    let view = (store.hooks().list_view)();
    let step = |minutes: i32| {
        store.command(GuideCommand::StepTime {
            minutes,
            view: view.clone(),
        })
    };
    match action {
        Action::JumpToNow => store.command(GuideCommand::JumpToNow),
        Action::HourBack => step(-HOUR),
        Action::HourForward => step(HOUR),
        Action::DayBack => step(-DAY),
        Action::DayForward => step(DAY),
        Action::ToggleGroups => {
            store.command(GuideCommand::ToggleGroups(view));
        }
        _ => {}
    }
}
