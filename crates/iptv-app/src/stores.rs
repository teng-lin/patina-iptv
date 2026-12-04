//! Feature stores carved out of the legacy composite UI handles.
//!
//! Each store owns its private reactive state, talks to host/runtime services
//! through a narrow port trait, and exposes typed commands and read-only
//! projections to its view.

pub(crate) mod guide_assign;
