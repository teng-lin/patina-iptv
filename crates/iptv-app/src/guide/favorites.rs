//! Shell entry points for favorite actions; state and persistence live in Runtime.

pub fn toggle(_ui: nsh_core::prelude::Owner, channel: usize) {
    crate::wiring::runtime_owner::runtime().toggle_favorite(channel);
}
pub fn reorder(_ui: nsh_core::prelude::Owner, key: &str, index: usize) {
    crate::wiring::runtime_owner::runtime().reorder_favorite(key, index);
}
/// A new app root must reload persisted favorites, including an applied restore.
pub fn reset() {
    crate::wiring::runtime_owner::runtime().reset_favorites();
}
/// The favorites on screen as catalog channels, in their order.
pub fn favorite_channels() -> Vec<usize> {
    crate::wiring::runtime_owner::runtime().favorite_channels()
}
/// The recently watched channels on screen, newest first.
pub fn recent_channels() -> Vec<usize> {
    crate::wiring::runtime_owner::runtime().recent_channels()
}
/// The catalog channel with `key`.
pub fn channel_of(key: &str) -> Option<usize> {
    crate::wiring::runtime_owner::runtime().favorites_channel_of(key)
}
/// A live channel started playing (by key).
pub fn played(key: &str) {
    crate::wiring::runtime_owner::runtime().record_played(key);
}
/// Ordered keys of the displayed source.
/// Root teardown only: queued edits outlive their UI owner and drain first.
pub fn flush_on_shutdown() -> bool {
    crate::wiring::runtime_owner::runtime().flush_favorites_on_shutdown()
}
/// The favorites of the view on screen missing from their playlists' latest
/// updates: (playlist, channel id), in the favorites order.
pub fn missing() -> Vec<(iptv_runtime::model::SourceId, String)> {
    crate::wiring::runtime_owner::runtime().missing_favorites()
}
