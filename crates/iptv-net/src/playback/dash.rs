//! Rewrite DASH resource locations without changing segment templates/timing.
//!
//! The manifest is read here as UTF-8, whatever it declares. A player's XML
//! parser follows the declaration: under ISO-2022-JP, say, an escape
//! sequence turns the bytes after it into other characters, and a
//! `SegmentURL` that is comment or character data here is an element there.
//! So only a manifest that every parser reads as the same text is
//! rewritten ([`same_text_for_every_parser`]).
use super::{MAX_MANIFEST, invalid, resolve, resolve_target};
use crate::FetchError;
use quick_xml::{
    NsReader, Writer,
    events::{BytesDecl, BytesStart, BytesText, Event},
    name::ResolveResult,
};
use reqwest::Url;
use std::time::Duration;

/// Refuses a manifest whose bytes a parser that honors the XML declaration
/// could read as another text than this rewriter does: one that is not
/// valid UTF-8, or that holds a C0 control character other than tab, line
/// feed and carriage return. XML 1.0 allows none of those, and the escape
/// among them is what switches character sets in the ISO-2022 encodings.
/// (A declared encoding is checked where the declaration is read.)
pub(super) fn same_text_for_every_parser(body: &[u8]) -> Result<(), FetchError> {
    if std::str::from_utf8(body).is_err() {
        return Err(invalid("DASH manifest is not UTF-8"));
    }
    if body
        .iter()
        .any(|byte| *byte < 0x20 && !matches!(byte, b'\t' | b'\n' | b'\r'))
    {
        return Err(invalid("DASH manifest holds control characters"));
    }
    Ok(())
}

/// Whether the XML declaration names an encoding that reads these bytes as
/// UTF-8 does: UTF-8 itself, or US-ASCII for a body that is ASCII.
pub(super) fn declares_this_text(declaration: &BytesDecl, body: &[u8]) -> bool {
    match declaration.encoding() {
        None => true,
        Some(Ok(name)) if name.eq_ignore_ascii_case("utf-8") => true,
        Some(Ok(name)) if name.eq_ignore_ascii_case("us-ascii") => body.is_ascii(),
        Some(_) => false,
    }
}

pub(super) const MAX_CLOCKS: usize = 8;

pub(super) struct RewrittenDash {
    pub(super) body: Vec<u8>,
    pub(super) clocks: Vec<Url>,
    pub(super) clock: Clock,
}

/// Whether a manifest needs a clock from the relay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Clock {
    /// It names one, or is not live.
    Settled,
    /// It is live without one, which can go here: the end of `MPD`.
    Missing(usize),
    /// It is live without one and has no content to hold one.
    Unplaceable,
}

impl Clock {
    /// `body` for a player that would otherwise find a clock of its own:
    /// `now` stands in for a missing one.
    pub(super) fn fill(self, mut body: Vec<u8>, now: std::time::SystemTime) -> Vec<u8> {
        if let Self::Missing(at) = self {
            let now = chrono::DateTime::<chrono::Utc>::from(now)
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
            let clock = format!(
                r#"<UTCTiming schemeIdUri="urn:mpeg:dash:utc:direct:2014" value="{now}"/>"#
            );
            body.splice(at..at, clock.into_bytes());
        }
        body
    }
}

fn clock_value(
    element: &BytesStart<'_>,
    base: &Url,
    prefix: &str,
    clocks: &mut Vec<Url>,
) -> Result<Option<String>, FetchError> {
    let mut scheme = None;
    let mut value = None;
    for attribute in element.attributes() {
        let attribute = attribute.map_err(|_| invalid("Invalid DASH clock"))?;
        let slot = match attribute.key.as_ref() {
            "schemeIdUri" => &mut scheme,
            "value" => &mut value,
            _ => continue,
        };
        *slot = Some(
            attribute
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .map_err(|_| invalid("Invalid DASH clock"))?
                .into_owned(),
        );
    }
    let value = value.ok_or_else(|| invalid("Missing DASH clock value"))?;
    match scheme.as_deref() {
        Some("urn:mpeg:dash:utc:direct:2012" | "urn:mpeg:dash:utc:direct:2014") => {
            chrono::DateTime::parse_from_rfc3339(&value)
                .map_err(|_| invalid("Invalid DASH clock timestamp"))?;
            Ok(None)
        }
        Some(
            "urn:mpeg:dash:utc:http-iso:2012"
            | "urn:mpeg:dash:utc:http-iso:2014"
            | "urn:mpeg:dash:utc:http-xsdate:2012"
            | "urn:mpeg:dash:utc:http-xsdate:2014",
        ) => {
            let clock = resolve_target(base, &value)?;
            if !clocks.contains(&clock) {
                if clocks.len() == MAX_CLOCKS {
                    return Err(invalid("Too many DASH clocks"));
                }
                clocks.push(clock);
            }
            resolve(&format!("{prefix}dash-clock/"), base, &value).map(Some)
        }
        _ => Err(invalid("Unsupported DASH clock")),
    }
}

const DASH_NAMESPACE: &str = "urn:mpeg:dash:schema:mpd:2011";
const XLINK_NAMESPACE: &str = "http://www.w3.org/1999/xlink";
const XML_NAMESPACE: &str = "http://www.w3.org/XML/1998/namespace";

fn dash_element(reader: &NsReader<&[u8]>, element: &BytesStart<'_>) -> bool {
    match reader.resolver().resolve_element(element.name()).0 {
        ResolveResult::Unbound => true,
        ResolveResult::Bound(namespace) => namespace.as_ref() == DASH_NAMESPACE,
        ResolveResult::Unknown(_) => false,
    }
}

struct BaseScope {
    inherited: Url,
    first_base: Option<Url>,
}

impl BaseScope {
    fn new(inherited: Url) -> Self {
        Self {
            inherited,
            first_base: None,
        }
    }

    fn effective(&self) -> &Url {
        self.first_base.as_ref().unwrap_or(&self.inherited)
    }
}

/// The longest length a manifest may declare: a year.
const MAX_DURATION_SECS: f64 = 31_536_000.0;

/// The latest start of a period. It counts from the presentation's start,
/// which a live channel keeps for as long as it is on air and may put at
/// the Unix epoch: over a century, far from any player's overflow.
const MAX_START_SECS: f64 = 4_000_000_000.0;

pub(super) fn parse_duration(value: &str) -> Option<Duration> {
    parse_bounded(value, MAX_DURATION_SECS)
}

fn parse_bounded(value: &str, max_secs: f64) -> Option<Duration> {
    let value = value.strip_prefix('P')?;
    let (days, clock) = value.split_once('T').unwrap_or((value, ""));
    if days.is_empty() && clock.is_empty() {
        return None;
    }
    let mut seconds = 0.0;
    if !days.is_empty() {
        let days = days.strip_suffix('D')?.parse::<u32>().ok()?;
        seconds += f64::from(days) * 86_400.0;
    }
    let mut rest = clock;
    for (unit, scale) in [('H', 3600.0), ('M', 60.0), ('S', 1.0)] {
        if let Some((part, remaining)) = rest.split_once(unit) {
            if part.is_empty()
                || !part
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (byte == b'.' && unit == 'S'))
            {
                return None;
            }
            seconds += part.parse::<f64>().ok()? * scale;
            rest = remaining;
        }
    }
    if !rest.is_empty() || seconds > max_secs {
        return None;
    }
    Duration::try_from_secs_f64(seconds).ok()
}

fn base_elements(body: &[u8]) -> Result<(bool, usize), FetchError> {
    let mut reader = NsReader::from_reader(body);
    let mut depth = 0usize;
    let mut root_base = false;
    let mut count = 0usize;
    loop {
        let event = reader
            .read_event()
            .map_err(|_| invalid("Invalid DASH manifest"))?;
        if let Event::Start(ref element) | Event::Empty(ref element) = event
            && dash_element(&reader, element)
            && element.local_name().as_ref() == "BaseURL"
        {
            root_base |= depth == 1;
            count += 1;
        }
        match event {
            Event::Start(_) => depth += 1,
            Event::End(_) => depth = depth.saturating_sub(1),
            Event::Eof => return Ok((root_base, count)),
            _ => {}
        }
    }
}

fn write_default_base(
    writer: &mut Writer<Vec<u8>>,
    tag: &str,
    url: &str,
) -> Result<(), FetchError> {
    writer
        .create_element(tag)
        .write_text_content(BytesText::new(url))
        .map_err(|_| invalid("Invalid DASH output"))?;
    Ok(())
}

/// Keep relative references in the output when URL joining gives the same
/// answer in the relay URL space. DASH templates inherited by a player then
/// use the representation's base, including the player's choice of CDN.
fn relay_reference(
    prefix: &str,
    base: &Url,
    value: &str,
    may_inherit_other_base: bool,
) -> Result<String, FetchError> {
    let mapped = resolve(prefix, base, value)?;
    let relative = Url::parse(value) == Err(url::ParseError::RelativeUrlWithoutBase);
    if relative {
        // A descendant or alternative can place this reference at a
        // different depth, where parent traversal escapes the origin and
        // the loopback capability would no longer encode the selected CDN.
        let path = value.split(['?', '#']).next().unwrap_or_default();
        if may_inherit_other_base
            && (path.bytes().any(|byte| byte.is_ascii_whitespace())
                || path.starts_with(['/', '\\'])
                || path.split(['/', '\\']).any(|part| {
                    ["..", ".%2e", "%2e.", "%2e%2e"]
                        .iter()
                        .any(|parent| part.eq_ignore_ascii_case(parent))
                }))
        {
            return Err(invalid("DASH reference requires an ambiguous base"));
        }
        let local_base = resolve(prefix, base, "")?;
        if Url::parse(&local_base)
            .and_then(|base| base.join(value))
            .is_ok_and(|joined| joined.as_str() == mapped)
        {
            return Ok(value.to_owned());
        }
        if may_inherit_other_base {
            return Err(invalid("DASH reference requires an ambiguous base"));
        }
    }
    Ok(mapped)
}

pub(super) fn rewrite_dash(
    body: &[u8],
    base: &Url,
    prefix: &str,
) -> Result<RewrittenDash, FetchError> {
    same_text_for_every_parser(body)?;
    let mut reader = NsReader::from_reader(body);
    let mut first = true;
    let mut writer = Writer::new(Vec::new());
    let mut bases = vec![BaseScope::new(base.clone())];
    let (has_root_base, base_count) = base_elements(body)?;
    let mut default_base = (!has_root_base)
        .then(|| resolve(prefix, base, ""))
        .transpose()?;
    let mut base_tag = String::from("BaseURL");
    let mut clocks = Vec::new();
    let mut names: Vec<Vec<u8>> = Vec::new();
    let mut root_seen = false;
    let mut dynamic = false;
    let mut has_clock = false;
    let mut root_end = None;
    let mut expanded_timeline = 0_u32;
    loop {
        let event = reader
            .read_event()
            .map_err(|_| invalid("Invalid DASH manifest"))?;
        let leading = std::mem::take(&mut first);
        if names.len() == 1 {
            let emit_base = match event {
                Event::Start(ref element) | Event::Empty(ref element) => {
                    element.local_name().as_ref() != "ProgramInformation"
                }
                Event::End(_) => true,
                _ => false,
            };
            if emit_base && let Some(url) = default_base.take() {
                write_default_base(&mut writer, &base_tag, &url)?;
            }
        }
        match event {
            // A declaration is one only at the very start; a parser that
            // took a later one for it would read the rest differently.
            Event::Decl(ref declaration) => {
                if !leading || !declares_this_text(declaration, body) {
                    return Err(invalid("Unsupported DASH encoding"));
                }
                writer
                    .write_event(event)
                    .map_err(|_| invalid("Invalid DASH output"))?;
            }
            Event::Start(ref start)
                if dash_element(&reader, start)
                    && matches!(start.local_name().as_ref(), "BaseURL" | "Location") =>
            {
                if names.is_empty() {
                    return Err(invalid("Unsupported XML playlist"));
                }
                let raw = reader
                    .read_text(start.name())
                    .map_err(|_| invalid("Invalid DASH URL"))?;
                let value =
                    quick_xml::escape::unescape(&raw).map_err(|_| invalid("Invalid DASH URL"))?;
                let value = value.trim();
                let rewritten = if start.local_name().as_ref() == "BaseURL" {
                    let scope = bases.last_mut().expect("root base");
                    let resolved = resolve_target(&scope.inherited, value)?;
                    let rewritten = if names.len() == 1 {
                        resolve(prefix, &scope.inherited, value)?
                    } else {
                        relay_reference(prefix, &scope.inherited, value, base_count > 1)?
                    };
                    scope.first_base.get_or_insert(resolved);
                    rewritten
                } else {
                    // A manifest reload uses the final MPD address, not a
                    // BaseURL that describes the locations of media assets.
                    resolve(prefix, base, value)?
                };
                writer
                    .write_event(Event::Start(start.clone()))
                    .map_err(|_| invalid("Invalid DASH output"))?;
                writer
                    .write_event(Event::Text(BytesText::new(&rewritten)))
                    .map_err(|_| invalid("Invalid DASH output"))?;
                writer
                    .write_event(Event::End(start.to_end()))
                    .map_err(|_| invalid("Invalid DASH output"))?;
            }
            Event::Start(ref start) | Event::Empty(ref start) => {
                let dash = dash_element(&reader, start);
                let local = start.local_name();
                // FFmpeg matches timeline names case-insensitively and
                // without their namespaces. Apply the same work limit.
                let timeline_entry = local.as_ref().eq_ignore_ascii_case("S");
                let segment_info = ["SegmentTemplate", "SegmentList", "SegmentBase"]
                    .iter()
                    .any(|name| local.as_ref().eq_ignore_ascii_case(name));
                // Media3 compares the raw clock name without namespace
                // processing in Media3 1.11.1. A same-named foreign element could override
                // an earlier, qualified clock in that parser.
                if names.len() == 1 && start.name().as_ref() == "UTCTiming" && !dash {
                    return Err(invalid("Foreign DASH clock"));
                }
                let clock = match (dash, local.as_ref()) {
                    (true, "UTCTiming") if names.len() == 1 => {
                        has_clock |= start.name().as_ref() == "UTCTiming";
                        clock_value(start, base, prefix, &mut clocks)?
                    }
                    (true, "ContentSteering") => {
                        return Err(invalid("DASH content steering is unsupported"));
                    }
                    _ => None,
                };
                if names.is_empty() {
                    if root_seen || !dash || start.local_name().as_ref() != "MPD" {
                        return Err(invalid("Unsupported XML playlist"));
                    }
                    root_seen = true;
                    if let Some((namespace, _)) = start.name().as_ref().rsplit_once(':') {
                        base_tag = format!("{namespace}:BaseURL");
                    }
                }

                let mut changed = BytesStart::new(start.name().as_ref().to_owned());
                let inherited = bases.last().expect("root base").effective().clone();
                for attr in start.attributes() {
                    let attr = attr.map_err(|_| invalid("Invalid DASH attribute"))?;
                    let key = attr.key.as_ref();
                    let (namespace, attribute_name) = reader.resolver().resolve_attribute(attr.key);
                    if attribute_name.as_ref() == "base"
                        && matches!(&namespace, ResolveResult::Bound(ns) if ns.as_ref() == XML_NAMESPACE)
                    {
                        return Err(invalid("DASH XML base is unsupported"));
                    }
                    let xlink = attribute_name.as_ref() == "href"
                        && matches!(namespace, ResolveResult::Bound(ns) if ns.as_ref() == XLINK_NAMESPACE);
                    let value = attr
                        .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                        .map_err(|_| invalid("Invalid DASH attribute"))?;
                    if names.is_empty() && key == "type" {
                        dynamic = value == "dynamic";
                    }
                    let normalized_name = attribute_name.as_ref().to_ascii_lowercase();
                    let duration_field = (names.is_empty()
                        && matches!(
                            normalized_name.as_str(),
                            "minimumupdateperiod"
                                | "timeshiftbufferdepth"
                                | "minbuffertime"
                                | "suggestedpresentationdelay"
                                | "mediapresentationduration"
                        ))
                        || (local.as_ref().eq_ignore_ascii_case("Period")
                            && normalized_name == "duration");
                    let period_start =
                        local.as_ref().eq_ignore_ascii_case("Period") && normalized_name == "start";
                    if duration_field && parse_duration(&value).is_none()
                        || period_start && parse_bounded(&value, MAX_START_SECS).is_none()
                    {
                        return Err(invalid("DASH duration exceeds limit"));
                    }
                    if timeline_entry {
                        // Leave room for the full timeline and FFmpeg's
                        // conversion to milliseconds during seek.
                        match normalized_name.as_str() {
                            "r" => {
                                let repeat = value
                                    .trim()
                                    .parse::<u32>()
                                    .map_err(|_| invalid("Unsupported DASH timeline repeat"))?;
                                expanded_timeline = expanded_timeline.saturating_add(repeat);
                            }
                            "t" if !value
                                .trim()
                                .parse::<u64>()
                                .is_ok_and(|ticks| ticks <= 1_000_000_000_000_000) =>
                            {
                                return Err(invalid("DASH timeline start exceeds limit"));
                            }
                            "d" if !value
                                .trim()
                                .parse::<u64>()
                                .is_ok_and(|ticks| (1..=10_000_000_000).contains(&ticks)) =>
                            {
                                return Err(invalid("DASH timeline duration exceeds limit"));
                            }
                            _ => {}
                        }
                    }
                    if segment_info {
                        let bounds = match normalized_name.as_str() {
                            "timescale" => Some(1..=1_000_000_000),
                            "startnumber" | "presentationtimeoffset" => {
                                Some(0..=100_000_000_000_000_000)
                            }
                            "duration" => Some(1..=10_000_000_000),
                            _ => None,
                        };
                        if let Some(bounds) = bounds
                            && !value
                                .trim()
                                .parse::<u64>()
                                .is_ok_and(|number| bounds.contains(&number))
                        {
                            return Err(invalid("DASH segment timing exceeds limit"));
                        }
                    }
                    let rewritten;
                    let resource_attribute = xlink
                        || (dash
                            && (start.local_name().as_ref() == "SegmentTemplate"
                                && key == "bitstreamSwitching"
                                || matches!(
                                    key,
                                    "media"
                                        | "initialization"
                                        | "index"
                                        | "sourceURL"
                                        | "href"
                                        | "xlink:href"
                                )));
                    let value = if let Some(clock) = clock.as_deref()
                        && key == "value"
                    {
                        clock
                    } else if resource_attribute
                        && !value.is_empty()
                        && value != "urn:mpeg:dash:resolve-to-zero:2013"
                    {
                        rewritten = relay_reference(prefix, &inherited, &value, base_count > 0)?;
                        rewritten.as_str()
                    } else {
                        &value
                    };
                    changed.push_attribute((key, value));
                }
                if timeline_entry {
                    expanded_timeline = expanded_timeline.saturating_add(1);
                    if expanded_timeline > 100_000 {
                        return Err(invalid("DASH timeline exceeds limit"));
                    }
                }
                if matches!(event, Event::Start(_)) {
                    bases.push(BaseScope::new(inherited));
                    names.push(start.local_name().as_ref().as_bytes().to_vec());
                    writer
                        .write_event(Event::Start(changed))
                        .map_err(|_| invalid("Invalid DASH output"))?;
                } else {
                    writer
                        .write_event(Event::Empty(changed))
                        .map_err(|_| invalid("Invalid DASH output"))?;
                }
            }
            Event::End(_) => {
                if names.pop().is_none() {
                    return Err(invalid("Invalid DASH nesting"));
                }
                bases.pop();
                if names.is_empty() {
                    root_end = Some(writer.get_ref().len());
                }
                writer
                    .write_event(event)
                    .map_err(|_| invalid("Invalid DASH output"))?;
            }
            Event::Eof => break,
            Event::DocType(_) => return Err(invalid("DASH document types are unsupported")),
            Event::GeneralRef(ref value) => {
                if !matches!(value.as_ref(), "amp" | "lt" | "gt" | "quot" | "apos")
                    && !value.as_ref().starts_with('#')
                {
                    return Err(invalid("DASH custom entities are unsupported"));
                }
                writer
                    .write_event(event)
                    .map_err(|_| invalid("Invalid DASH output"))?;
            }
            _ => {
                writer
                    .write_event(event)
                    .map_err(|_| invalid("Invalid DASH output"))?;
            }
        }
        if writer.get_ref().len() > MAX_MANIFEST * 8 || bases.len() > 128 {
            return Err(invalid("DASH manifest exceeds limit"));
        }
    }
    if !root_seen || !names.is_empty() {
        return Err(invalid("Unclosed DASH element"));
    }
    Ok(RewrittenDash {
        body: writer.into_inner(),
        clocks,
        clock: match root_end {
            _ if !dynamic || has_clock => Clock::Settled,
            Some(at) => Clock::Missing(at),
            None => Clock::Unplaceable,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rewrite_dash(body: &[u8], base: &Url, prefix: &str) -> Result<Vec<u8>, FetchError> {
        super::rewrite_dash(body, base, prefix).map(|dash| dash.body)
    }
    #[test]
    fn nested_bases_templates_and_absolute_segments_stay_on_relay() {
        let base = Url::parse("https://origin.example.test/manifest/main.mpd").unwrap();
        let body = b"<MPD><BaseURL>../video/</BaseURL><Period><AdaptationSet>\
<Representation><SegmentTemplate initialization=\"init.mp4\" \
media=\"part-$Number$.m4s\" index=\"https://cdn.example.test/index\"/>\
<SegmentList><SegmentURL media=\"https://cdn.example.test/one.m4s\"/>\
</SegmentList></Representation></AdaptationSet></Period></MPD>";
        let out = String::from_utf8(rewrite_dash(body, &base, "http://127.0.0.1:1/cap/").unwrap())
            .unwrap();
        assert!(
            out.contains("http://127.0.0.1:1/cap/https://origin.example.test/video/")
                && out.contains(r#"media="part-$Number$.m4s""#),
            "{out}"
        );
        assert!(out.contains("http://127.0.0.1:1/cap/https://cdn.example.test/one.m4s"));
        assert!(out.contains("index=\"http://127.0.0.1:1/cap/https://cdn.example.test/index\""));
        assert!(rewrite_dash(b"<!DOCTYPE MPD><MPD/>", &base, "http://local/").is_err());
        assert!(rewrite_dash(br#"<MPD><UTCTiming schemeIdUri="urn:mpeg:dash:utc:ntp:2014" value="http://127.0.0.1/private"/></MPD>"#, &base, "http://local/").is_err());
    }
    #[test]
    fn sibling_bases_resolve_against_parent_and_templates_stay_inherited() {
        let base = Url::parse("https://origin.example.test/manifest/main.mpd").unwrap();
        let xml = br#"<d:MPD xmlns:d="urn:mpeg:dash:schema:mpd:2011" xmlns:ref="http://www.w3.org/1999/xlink">
            <d:BaseURL>cdn-a/</d:BaseURL><d:BaseURL>cdn-b/</d:BaseURL>
            <d:Location>new/main.mpd</d:Location>
            <d:Period ref:href="https://origin.example.test/linked.xml">
              <d:AdaptationSet><d:SegmentTemplate media="$RepresentationID$/segment-$Time$.m4s"/>
                <d:Representation id="audio"><d:BaseURL>audio/</d:BaseURL></d:Representation>
                <d:Representation id="video"><d:BaseURL>video/</d:BaseURL></d:Representation>
              </d:AdaptationSet>
            </d:Period></d:MPD>"#;
        let prefix = "http://127.0.0.1:1/cap/";
        let out = String::from_utf8(rewrite_dash(xml, &base, prefix).unwrap()).unwrap();
        for fragment in [
            "https://origin.example.test/manifest/cdn-a/</d:BaseURL>",
            "https://origin.example.test/manifest/cdn-b/</d:BaseURL>",
            "https://origin.example.test/manifest/new/main.mpd</d:Location>",
            "<d:BaseURL>audio/</d:BaseURL>",
            "<d:BaseURL>video/</d:BaseURL>",
            r#"media="$RepresentationID$/segment-$Time$.m4s""#,
            r#"ref:href="http://127.0.0.1:1/cap/https://origin.example.test/linked.xml""#,
        ] {
            assert!(out.contains(fragment), "{fragment}: {out}");
        }
    }

    #[test]
    fn origin_relative_templates_cannot_override_representation_bases() {
        refused(br#"<MPD><Period><AdaptationSet>
            <SegmentTemplate media="/segments/$Number$.m4s"/>
            <Representation id="video"><BaseURL>https://cdn.example.test/media/</BaseURL></Representation>
        </AdaptationSet></Period></MPD>"#);
        refused(br#"<MPD>
            <BaseURL>https://first.example.test/more/deep/</BaseURL>
            <BaseURL>https://second.example.test/</BaseURL>
            <Period><AdaptationSet><SegmentTemplate media="../segment-$Number$.m4s"/></AdaptationSet></Period>
        </MPD>"#);
        refused(br#"<MPD><BaseURL>https://first.example.test/more/deep/</BaseURL>
            <Period><AdaptationSet><SegmentTemplate media="..&#x9;/segment-$Number$.m4s"/></AdaptationSet></Period>
        </MPD>"#);
    }

    #[test]
    fn native_timeline_work_is_bounded() {
        for attributes in [
            r#"d="2000" r="-1""#,
            r#"d="2000" r="100000""#,
            r#"d="9223372036854775807""#,
            r#"t="9223372036854775807" d="2000""#,
            r#"t="100000000000000000" d="2000""#,
        ] {
            refused(format!("<MPD><Period><SegmentTemplate><SegmentTimeline><S {attributes}/></SegmentTimeline></SegmentTemplate></Period></MPD>").as_bytes());
        }
    }

    #[test]
    fn timeline_limits_also_cover_native_name_matching() {
        refused(
            br#"<MPD xmlns:other="urn:example">
          <Period><segmenttemplate><segmenttimeline>
            <other:s d="2000" other:R="100000"/>
          </segmenttimeline></segmenttemplate></Period></MPD>"#,
        );
        refused(
            br#"<MPD><Period><segmenttemplate TIMESCALE="9223372036854775807"/></Period></MPD>"#,
        );
    }

    #[test]
    fn manifest_durations_are_finite_and_bounded() {
        assert_eq!(
            parse_duration("P1DT1H2M3.5S"),
            Some(Duration::from_millis(90_123_500))
        );
        refused(br#"<MPD minBufferTime="PT99999999999999S"><Period/></MPD>"#);
        refused(br#"<MPD type="dynamic"><Period duration="PTinfS"/></MPD>"#);
    }

    /// A live channel's current period starts as long after the
    /// presentation as the channel has been on air: more than a year, or
    /// 57 when it counts from the epoch.
    #[test]
    fn a_live_period_may_start_years_into_the_presentation() {
        let base = Url::parse("https://origin.example.test/main.mpd").unwrap();
        for start in ["PT12586H28M45.7433670S", "PT1800000000S"] {
            let xml = format!(r#"<MPD type="dynamic"><Period start="{start}"/></MPD>"#);
            assert!(rewrite_dash(xml.as_bytes(), &base, "http://local/").is_ok());
            // The same value as a length is still refused.
            refused(xml.replace(" start=", " duration=").as_bytes());
        }
        refused(br#"<MPD type="dynamic"><Period start="PT99999999999999S"/></MPD>"#);
        refused(br#"<MPD type="dynamic"><Period start="PTinfS"/></MPD>"#);
    }

    #[test]
    fn only_a_live_manifest_without_a_clock_is_given_one() {
        const CLOCK: &str = r#"<UTCTiming schemeIdUri="urn:mpeg:dash:utc:direct:2014" value="2026-12-03T15:10:00.250Z"/>"#;
        let base = Url::parse("https://origin.example.test/main.mpd").unwrap();
        let now = std::time::UNIX_EPOCH + std::time::Duration::from_millis(1_796_310_600_250);
        let filled = |xml: &str| {
            let dash = super::rewrite_dash(xml.as_bytes(), &base, "http://local/").unwrap();
            let plain = String::from_utf8(dash.body.clone()).unwrap();
            let filled = String::from_utf8(dash.clock.fill(dash.body, now)).unwrap();
            (plain, filled)
        };
        // Inside the root, whatever follows it.
        for (xml, end) in [
            (r#"<MPD type="dynamic"><Period/></MPD>"#, "</MPD>"),
            (
                "<MPD type=\"dynamic\"><Period/></MPD>\n<!-- end -->\n",
                "</MPD>\n<!-- end -->\n",
            ),
        ] {
            let (plain, filled) = filled(xml);
            assert_eq!(filled, plain.replace(end, &format!("{CLOCK}{end}")));
            assert_ne!(filled, plain);
        }
        let own = CLOCK.replace("2026", "2025");
        for settled in [
            r#"<MPD type="static"><Period/></MPD>"#.to_owned(),
            format!(r#"<MPD type="dynamic"><Period/>{own}</MPD>"#),
        ] {
            let (plain, filled) = filled(&settled);
            assert_eq!(filled, plain);
        }
        let empty = super::rewrite_dash(br#"<MPD type="dynamic"/>"#, &base, "http://local/");
        assert_eq!(empty.unwrap().clock, Clock::Unplaceable);
    }

    #[test]
    fn inline_clock_values_must_be_iso_timestamps() {
        let base = Url::parse("https://origin.example.test/main.mpd").unwrap();
        for (value, accepted) in [
            ("2026-12-03T15:10:00.250Z", true),
            ("http://example.test/clock", false),
        ] {
            let xml = format!(
                r#"<MPD><UTCTiming schemeIdUri="urn:mpeg:dash:utc:direct:2014" value="{value}"/></MPD>"#
            );
            assert_eq!(
                rewrite_dash(xml.as_bytes(), &base, "http://local/").is_ok(),
                accepted
            );
        }
    }

    const HIDDEN: &str = "http://192.0.2.7/direct.m4s";

    fn refused(body: &[u8]) {
        let base = Url::parse("https://origin.example.test/main.mpd").unwrap();
        assert!(
            rewrite_dash(body, &base, "http://local/").is_err(),
            "accepted: {:?}",
            String::from_utf8_lossy(body)
        );
    }

    /// The reported confusion: under ISO-2022-JP the bytes after an escape
    /// sequence are two-byte characters, among them the `--` that would
    /// end this comment, so the element after it is real for a parser that
    /// follows the declaration and commented out here.
    #[test]
    fn a_declared_encoding_other_than_utf8_or_ascii_is_refused() {
        refused(
            format!(
                "<?xml version=\"1.0\" encoding=\"ISO-2022-JP\"?><MPD><Period><!-- \x1b$B--\x1b(B>\
                 <SegmentList><SegmentURL media=\"{HIDDEN}\"/></SegmentList><!-- --></Period></MPD>"
            )
            .as_bytes(),
        );
        // The declaration alone refuses it, without the escape bytes.
        for encoding in [
            "ISO-2022-JP",
            "iso-8859-1",
            "UTF-16",
            "UTF-7",
            "Shift_JIS",
            "utf8",
            "",
        ] {
            refused(format!("<?xml version=\"1.0\" encoding=\"{encoding}\"?><MPD/>").as_bytes());
        }
        // Declared ASCII with bytes that are not: two readings again.
        refused("<?xml version=\"1.0\" encoding=\"US-ASCII\"?><MPD><!-- é --></MPD>".as_bytes());
        // Only the first thing in a document is its declaration.
        refused(b"<MPD><?xml version=\"1.0\" encoding=\"UTF-8\"?></MPD>");
        refused(b"<!-- --><?xml version=\"1.0\"?><MPD/>");
    }

    #[test]
    fn an_escape_byte_or_another_control_character_is_refused() {
        // No declaration: a parser may still be told the encoding (or
        // guess it), and XML allows the byte in no encoding.
        refused(
            format!(
                "<MPD><Period><!-- \x1b$B--\x1b(B><SegmentList><SegmentURL media=\"{HIDDEN}\"/>\
                 </SegmentList><!-- --></Period></MPD>"
            )
            .as_bytes(),
        );
        for control in [0x00, 0x01, 0x08, 0x0b, 0x0c, 0x0e, 0x0f, 0x1b, 0x1f] {
            let mut body = b"<MPD><!-- ".to_vec();
            body.push(control);
            body.extend_from_slice(b" --></MPD>");
            refused(&body);
        }
        // Not UTF-8 at all.
        refused(b"<MPD><!-- \xe9 --></MPD>");
        refused(b"<MPD><!-- \xff\xfe --></MPD>");
    }

    #[test]
    fn utf8_and_ascii_declarations_and_ordinary_white_space_remain_valid() {
        let base = Url::parse("https://origin.example.test/main.mpd").unwrap();
        for declaration in [
            "<?xml version=\"1.0\"?>",
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
            "<?xml version=\"1.0\" encoding=\"utf-8\" standalone=\"yes\"?>",
            "<?xml version='1.0' encoding='US-ASCII'?>",
            "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
        ] {
            let body = format!(
                "{declaration}\r\n<MPD>\n\t<Period>\r\n<SegmentList>\
                 <SegmentURL media=\"one.m4s\"/></SegmentList></Period>\n</MPD>\n"
            );
            let out = String::from_utf8(
                rewrite_dash(body.as_bytes(), &base, "http://127.0.0.1:1/cap/").unwrap(),
            )
            .unwrap();
            assert!(
                out.contains(r#"media="one.m4s""#)
                    && out.contains("http://127.0.0.1:1/cap/https://origin.example.test/main.mpd"),
                "{declaration}: {out}"
            );
        }
        // Text outside ASCII is fine where UTF-8 is declared or implied.
        let body = "<?xml version=\"1.0\" encoding=\"UTF-8\"?><MPD><!-- Cañal --></MPD>";
        assert!(rewrite_dash(body.as_bytes(), &base, "http://local/").is_ok());
    }

    #[test]
    fn standard_entities_and_resolve_to_zero_remain_valid() {
        let base = Url::parse("https://origin.example.test/main.mpd").unwrap();
        let body = br#"<MPD><ProgramInformation><Title>A &amp; B &#65;</Title></ProgramInformation><Period xlink:href="urn:mpeg:dash:resolve-to-zero:2013"/></MPD>"#;
        let out = String::from_utf8(rewrite_dash(body, &base, "http://local/").unwrap()).unwrap();
        assert!(out.contains("A &amp; B &#65;"));
        assert!(out.contains("xlink:href=\"urn:mpeg:dash:resolve-to-zero:2013\""));
        assert!(rewrite_dash(b"<MPD>&custom;</MPD>", &base, "http://local/").is_err());
    }
}
