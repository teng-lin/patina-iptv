//! Round two crossing records, source measurements and scanner fixtures.

#[cfg(test)]
mod fixtures;
mod league_literals;
mod measure;
mod model;
mod report;
mod scan;
mod source;
mod walk;

pub(super) use report::write_report;
