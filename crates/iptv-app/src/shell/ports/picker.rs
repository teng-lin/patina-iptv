//! Runtime data needed by playback's picture picker.

use std::rc::Rc;

use iptv_runtime::Runtime;

use crate::stores::player::PicturePickerPort;

#[derive(Clone)]
pub(crate) struct LivePickerPort(pub(crate) Rc<Runtime>);

impl PicturePickerPort for LivePickerPort {
    fn channel_identity_json(&self, key: &str) -> Option<String> {
        let schedule = self.0.schedule();
        let channel = schedule.find_channel(key)?;
        let identity = self.0.search_channel_identity(&*schedule, channel)?;
        Some(
            serde_json::json!([identity.source, identity.incarnation(), identity.content])
                .to_string(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_port_serializes_the_runtime_channel_identity() {
        let directory = tempfile::tempdir().unwrap();
        let runtime = crate::wiring::runtime_owner::new_runtime(directory.path().to_owned());
        runtime.set_test_schedule(Rc::new(iptv_core::guide::SyntheticSchedule));
        let port = LivePickerPort(Rc::new(runtime));
        assert_eq!(port.channel_identity_json("missing-fixture-key"), None);
        assert_eq!(
            port.channel_identity_json("synthetic:1").as_deref(),
            Some(r#"[null,null,"synthetic:1"]"#),
        );
    }
}
