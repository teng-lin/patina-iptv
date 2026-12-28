//! `itv/get_epg_info`: the guide of every channel in one reply,
//! `{"js":{"data":{"<channel id>":[{…}, …]}}}`.
//!
//! Programs are handed to the caller as serde reaches them, so only one
//! channel's rows are held besides the reply itself.

use std::fmt;

use serde::Deserializer;
use serde::de::{self, DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::Value;

use crate::error::ProviderError;
use crate::http::HttpResponse;
use crate::lenient::{Obj, list_items};

/// A refusal is a short text or JSON body. A longer reply is a guide and is
/// not searched for one.
const MAX_REFUSAL_BYTES: usize = 64 << 10;

/// One program of a portal's guide.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuideProgram {
    /// Unix seconds.
    pub start: i64,
    /// Unix seconds, when the portal gives an end after the start.
    pub stop: Option<i64>,
    pub title: String,
    pub description: Option<String>,
    pub category: Option<String>,
}

/// Counters of one guide reply.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GuideStats {
    /// Channels with at least one usable program.
    pub channels: u64,
    pub programs: u64,
    /// Rows skipped for a missing or unusable start.
    pub without_start: u64,
    /// Rows skipped for a missing title.
    pub without_title: u64,
}

/// Reads a `get_epg_info` reply. `each` gets a channel id (the portal's own,
/// [`crate::model::Channel::provider_id`]) with its programs and returns
/// whether to go on. A portal without a guide answers an empty body, list or
/// scalar: no channels, not an error.
pub fn read_guide(
    response: &HttpResponse,
    each: &mut dyn FnMut(&str, Vec<GuideProgram>) -> bool,
) -> Result<GuideStats, ProviderError> {
    if !response.is_success() {
        return Err(ProviderError::HttpStatus(response.status));
    }
    if response.body.len() <= MAX_REFUSAL_BYTES {
        if let Some(refusal) = super::classify_auth_failure(response) {
            return Err(refusal.into_error().into());
        }
        if let Some(error) = super::parse::portal_error(response) {
            return Err(error.into());
        }
    }
    let body = response
        .body
        .strip_prefix(b"\xEF\xBB\xBF")
        .unwrap_or(&response.body);
    let mut stats = GuideStats::default();
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(stats);
    }
    let mut stopped = false;
    let mut json = serde_json::Deserializer::from_slice(body);
    let read = Node {
        level: Level::Envelope,
        stats: &mut stats,
        stopped: &mut stopped,
        each,
    }
    .deserialize(&mut json)
    .and_then(|()| json.end());
    match read {
        Err(_) if !stopped => Err(ProviderError::InvalidBody("invalid portal guide".into())),
        _ => Ok(stats),
    }
}

#[derive(Clone, Copy)]
enum Level {
    Envelope,
    Js,
    Data,
}

struct Node<'a> {
    level: Level,
    stats: &'a mut GuideStats,
    stopped: &'a mut bool,
    each: &'a mut dyn FnMut(&str, Vec<GuideProgram>) -> bool,
}

impl Node<'_> {
    fn channel(&mut self, id: &str, rows: &Value) -> bool {
        let mut programs = Vec::new();
        for row in list_items(rows)
            .unwrap_or_default()
            .into_iter()
            .filter_map(Obj::of)
        {
            let Some(start) = row.i64("start_timestamp").filter(|t| *t > 0) else {
                self.stats.without_start += 1;
                continue;
            };
            let Some(title) = row.str("name") else {
                self.stats.without_title += 1;
                continue;
            };
            programs.push(GuideProgram {
                start,
                stop: row.i64("stop_timestamp").filter(|t| *t > start),
                title,
                description: row.str("descr"),
                category: row.str("category"),
            });
        }
        if programs.is_empty() {
            return true;
        }
        self.stats.channels += 1;
        self.stats.programs += programs.len() as u64;
        (self.each)(id, programs)
    }
}

impl<'de> DeserializeSeed<'de> for Node<'_> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Node<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a portal guide")
    }

    fn visit_map<A: MapAccess<'de>>(mut self, mut a: A) -> Result<(), A::Error> {
        let (wanted, next) = match self.level {
            Level::Envelope => ("js", Level::Js),
            Level::Js => ("data", Level::Data),
            Level::Data => {
                while let Some(id) = a.next_key::<String>()? {
                    let rows = a.next_value::<Value>()?;
                    if !self.channel(id.trim(), &rows) {
                        *self.stopped = true;
                        return Err(de::Error::custom("stopped"));
                    }
                }
                return Ok(());
            }
        };
        while let Some(key) = a.next_key::<String>()? {
            if key == wanted {
                a.next_value_seed(Node {
                    level: next,
                    stats: &mut *self.stats,
                    stopped: &mut *self.stopped,
                    each: &mut *self.each,
                })?;
            } else {
                a.next_value::<IgnoredAny>()?;
            }
        }
        Ok(())
    }

    // PHP writes an empty map as `[]`.
    fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<(), A::Error> {
        while a.next_element::<IgnoredAny>()?.is_some() {}
        Ok(())
    }

    fn visit_str<E: de::Error>(self, _: &str) -> Result<(), E> {
        Ok(())
    }
    fn visit_bool<E: de::Error>(self, _: bool) -> Result<(), E> {
        Ok(())
    }
    fn visit_i64<E: de::Error>(self, _: i64) -> Result<(), E> {
        Ok(())
    }
    fn visit_u64<E: de::Error>(self, _: u64) -> Result<(), E> {
        Ok(())
    }
    fn visit_f64<E: de::Error>(self, _: f64) -> Result<(), E> {
        Ok(())
    }
    fn visit_unit<E: de::Error>(self) -> Result<(), E> {
        Ok(())
    }
}
