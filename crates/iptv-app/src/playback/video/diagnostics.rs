//! Android video samples written to the app's exportable diagnostic log.

use serde_json::{Value, json};

pub(super) fn log_android(surface: usize, data: &Value) {
    if let Some(record) = android_record(surface, data) {
        log::info!(target: "iptv_app::playback::android_stats", "{record}");
    }
}

fn android_record(surface: usize, data: &Value) -> Option<Value> {
    let entry = data.get("entry")?.as_u64()?;
    let mut record = json!({
        "surface": surface,
        "entry": entry,
        "buffering": data.get("buffering")?.as_bool()?,
        "paused": data.get("paused")?.as_bool()?,
    });
    // Only numeric measurements cross into the log. Never copy provider metadata.
    for field in [
        "width",
        "height",
        "declared_fps",
        "speed",
        "buffer_ms",
        "display_hz",
        "decoder_generation",
        "dropped_buffers",
        "dropped_inputs",
        "window_ms",
        "releases",
        "codec_rendered",
        "max_release_gap_us",
        "release_age_us",
    ] {
        record[field] = data[field].as_number().map_or(Value::Null, |n| json!(n));
    }
    Some(record)
}

#[cfg(test)]
mod tests {
    use super::android_record;
    use serde_json::json;

    #[test]
    fn android_sample_logs_only_allowlisted_measurements() {
        let event = json!({
            "entry": 3, "buffering": false, "paused": true, "declared_fps": 59.94,
            "width": "fixture-title", "url": "https://synthetic.example.test/stream"
        });
        let record = android_record(1, &event).unwrap();
        assert_eq!(record["surface"], 1);
        assert_eq!(record["entry"], 3);
        assert_eq!(record["declared_fps"], 59.94);
        assert_eq!(record["paused"], true);
        assert!(record["width"].is_null());
        assert!(record["codec_rendered"].is_null());
        assert!(record.get("url").is_none());
        assert!(android_record(0, &json!({"entry": "invalid"})).is_none());
    }
}
