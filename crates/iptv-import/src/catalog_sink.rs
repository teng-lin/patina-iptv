//! Streaming catalog destination. A failed import must never publish its stage.
use crate::SinkError;
pub use iptv_providers::xtream::CatalogRow;

pub trait CatalogSink: Send {
    /// Begin a rollback boundary (an optional provider list may fail).
    fn begin_step(&mut self) -> Result<(), SinkError> {
        Ok(())
    }
    fn push(&mut self, row: CatalogRow) -> Result<(), SinkError>;
    /// Commit this list to the private stage, or discard it on failure.
    fn end_step(&mut self, success: bool) -> Result<(), SinkError>;
    /// Stage server-owned VOD progress along with its catalog row.
    fn provider_progress(
        &mut self,
        _kind: iptv_core::vod::Kind,
        _id: &iptv_providers::ContentId,
        _progress: iptv_core::vod::Progress,
    ) -> Result<(), SinkError> {
        Ok(())
    }
    fn finish(&mut self) -> Result<(), SinkError>;
}
