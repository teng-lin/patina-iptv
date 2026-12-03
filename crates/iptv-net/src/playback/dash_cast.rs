//! Narrow DASH profile for receivers that may request only opaque relay routes.
use super::{MAX_OPAQUE_BYTES, MAX_OPAQUE_URL, dash::MAX_CLOCKS, invalid, resolve_target};
use crate::FetchError;
use quick_xml::{
    NsReader, Writer,
    events::{BytesEnd, BytesStart, Event},
    name::ResolveResult,
};
use reqwest::Url;
use std::{
    collections::{
        BTreeMap, HashMap, VecDeque,
        hash_map::{Entry, RandomState},
    },
    hash::BuildHasher,
    time::Duration,
};
use tokio::time::Instant;

const DASH_NS: &str = "urn:mpeg:dash:schema:mpd:2011";
const MAX_NODES: usize = 8_192;
const MAX_REPRESENTATIONS: usize = 48;
const MAX_SNAPSHOTS: usize = 4;
const MAX_SNAPSHOT_BYTES: usize = MAX_OPAQUE_BYTES / MAX_SNAPSHOTS;
const MAX_SEGMENTS: u64 = 100_000;
const GRACE: Duration = Duration::from_secs(20);

#[derive(Default)]
pub(super) struct Routes {
    hash: RandomState,
    snapshots: VecDeque<Snapshot>,
    completed_root: u64,
}

struct Snapshot {
    routes: HashMap<String, Target>,
    replaced: Option<Instant>,
}

#[derive(Debug, PartialEq, Eq)]
enum Target {
    Media(Url),
    Clock(Url),
    Segments(Box<SegmentRoute>),
}

#[derive(Debug, PartialEq, Eq)]
struct SegmentRoute {
    base: Url,
    template: SegmentTemplate,
    origin: url::Origin,
    window: Availability,
}

#[derive(Debug, PartialEq, Eq)]
enum Availability {
    Listed(Window),
    Live(LiveDuration),
}

#[derive(Debug, PartialEq, Eq)]
struct LiveDuration {
    observed_at: Instant,
    observed_age: Duration,
    depth: Duration,
    duration: Option<Duration>,
    timescale: u64,
    delta: u64,
    first: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Window {
    first_number: u64,
    runs: Vec<Run>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Run {
    start: u64,
    delta: u64,
    count: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Number,
    Time,
}

#[derive(Debug, PartialEq, Eq)]
struct SegmentTemplate {
    head: String,
    tail: String,
    field: Field,
    width: usize,
}

impl LiveDuration {
    fn window(&self, now: Instant) -> Option<Window> {
        let age = self
            .observed_age
            .checked_add(now.saturating_duration_since(self.observed_at))?;
        let begin = to_ticks(age.saturating_sub(self.depth), self.timescale)? / self.delta;
        let mut end = to_ticks(age, self.timescale)? / self.delta;
        if let Some(duration) = self.duration {
            end = end.min(segment_count(duration, self.timescale, self.delta)?);
        }
        duration_window(self.first, begin, end, self.delta)
    }
}

impl Availability {
    fn bounds(&self, now: Instant) -> Option<std::borrow::Cow<'_, Window>> {
        match self {
            Self::Listed(window) => Some(std::borrow::Cow::Borrowed(window)),
            Self::Live(window) => window.window(now).map(std::borrow::Cow::Owned),
        }
    }
}

fn to_ticks(value: Duration, timescale: u64) -> Option<u64> {
    u64::try_from(value.as_nanos() * u128::from(timescale) / 1_000_000_000).ok()
}

fn segment_count(value: Duration, timescale: u64, delta: u64) -> Option<u64> {
    let numerator = value.as_nanos() * u128::from(timescale);
    let denominator = u128::from(delta) * 1_000_000_000;
    u64::try_from(numerator.div_ceil(denominator)).ok()
}

fn duration_window(first: u64, begin: u64, end: u64, delta: u64) -> Option<Window> {
    let count = end
        .checked_sub(begin)
        .filter(|count| (1..=MAX_SEGMENTS).contains(count))?;
    let first_number = first.checked_add(begin)?;
    first_number.checked_add(count)?;
    let start = begin.checked_mul(delta)?;
    Some(Window {
        first_number,
        runs: vec![Run {
            start,
            delta,
            count,
        }],
    })
}

impl Window {
    fn contains(&self, field: Field, value: u64) -> bool {
        match field {
            Field::Number => value
                .checked_sub(self.first_number)
                .is_some_and(|offset| offset < self.runs.iter().map(|run| run.count).sum()),
            Field::Time => self.runs.iter().any(|run| {
                value.checked_sub(run.start).is_some_and(|offset| {
                    offset.is_multiple_of(run.delta) && offset / run.delta < run.count
                })
            }),
        }
    }
}

impl Routes {
    /// Order completions by when the root fetch started. An old response
    /// cannot publish or retire a newer window, even after that window expires.
    fn complete_root(&mut self, request: u64) -> bool {
        if request <= self.completed_root {
            return false;
        }
        self.completed_root = request;
        true
    }

    pub(super) fn lookup(&mut self, path: &str) -> Option<(Url, bool)> {
        let now = Instant::now();
        self.expire(now);
        let (id, value) = path
            .split_once('/')
            .map_or((path, None), |(id, value)| (id, Some(value)));
        for snapshot in &self.snapshots {
            match (snapshot.routes.get(id), value) {
                (Some(Target::Media(url)), None) => return Some((url.clone(), false)),
                (Some(Target::Clock(url)), None) => return Some((url.clone(), true)),
                (Some(Target::Segments(route)), Some(value)) => {
                    let index = digits(value.strip_suffix(".m4s")?)?;
                    if !route
                        .window
                        .bounds(snapshot.replaced.unwrap_or(now))
                        .is_some_and(|window| window.contains(route.template.field, index))
                    {
                        continue;
                    }
                    let address = route.template.expand(index);
                    return resolve_target(&route.base, &address)
                        .ok()
                        .filter(|url| {
                            url.as_str().len() <= MAX_OPAQUE_URL && url.origin() == route.origin
                        })
                        .map(|url| (url, false));
                }
                _ => {}
            }
        }
        None
    }

    fn expire(&mut self, now: Instant) {
        self.snapshots.retain(|snapshot| {
            snapshot
                .replaced
                .is_none_or(|replaced| now.duration_since(replaced) <= GRACE)
        });
    }

    fn retire_current(&mut self) {
        if let Some(current) = self.snapshots.front_mut()
            && current.replaced.is_none()
        {
            current.replaced = Some(Instant::now());
        }
    }

    pub(super) fn reject_root(&mut self, request: u64) -> bool {
        if !self.complete_root(request) {
            return false;
        }
        self.retire_current();
        true
    }

    pub(super) fn rewrite_root(
        &mut self,
        request: u64,
        body: &[u8],
        base: &Url,
        prefix: &str,
    ) -> Option<Result<Vec<u8>, FetchError>> {
        if !self.complete_root(request) {
            return None;
        }
        let result = self.rewrite(body, base, prefix);
        if result.is_err() {
            self.retire_current();
        }
        Some(result)
    }

    pub(super) fn preview_root(
        &self,
        body: &[u8],
        base: &Url,
        prefix: &str,
    ) -> Result<Vec<u8>, FetchError> {
        self.render(body, base, prefix)
            .map(|(manifest, _)| manifest)
    }

    fn render(
        &self,
        body: &[u8],
        base: &Url,
        prefix: &str,
    ) -> Result<(Vec<u8>, HashMap<String, Target>), FetchError> {
        let mut root = parse(body)?;
        let mut batch = Batch {
            hash: &self.hash,
            routes: HashMap::new(),
            bytes: 0,
            clocks: 0,
        };
        rewrite_root(&mut root, base, prefix, &mut batch)?;
        let mut writer = Writer::new(Vec::new());
        root.write(&mut writer)?;
        let output = writer.into_inner();
        if output.len() > super::MAX_MANIFEST {
            return Err(invalid("DASH manifest exceeds limit"));
        }
        Ok((output, batch.routes))
    }

    fn rewrite(&mut self, body: &[u8], base: &Url, prefix: &str) -> Result<Vec<u8>, FetchError> {
        // Publish only a complete snapshot. The most recent remains usable
        // until a successful refresh. Keep a bounded set of older windows.
        let (output, routes) = self.render(body, base, prefix)?;
        let now = Instant::now();
        self.expire(now);
        if let Some(current) = self.snapshots.front_mut() {
            if current.routes == routes && current.replaced.is_none() {
                return Ok(output);
            }
            current.replaced.get_or_insert(now);
        }
        self.snapshots.push_front(Snapshot {
            routes,
            replaced: None,
        });
        self.snapshots.truncate(MAX_SNAPSHOTS);
        Ok(output)
    }
}

struct Batch<'a> {
    hash: &'a RandomState,
    routes: HashMap<String, Target>,
    bytes: usize,
    clocks: usize,
}

impl Batch<'_> {
    fn add(
        &mut self,
        identity: impl std::hash::Hash,
        target: Target,
    ) -> Result<String, FetchError> {
        let id = format!("{:016x}", self.hash.hash_one(identity));
        match self.routes.entry(id.clone()) {
            Entry::Occupied(entry) if *entry.get() != target => {
                return Err(invalid("DASH playback link collision"));
            }
            Entry::Occupied(_) => {}
            Entry::Vacant(entry) => {
                let bytes = match &target {
                    Target::Media(url) | Target::Clock(url) => url.as_str().len(),
                    Target::Segments(route) => {
                        route.base.as_str().len()
                            + route.template.head.len()
                            + route.template.tail.len()
                    }
                };
                let clocks = self.clocks + usize::from(matches!(target, Target::Clock(_)));
                if self.bytes + bytes > MAX_SNAPSHOT_BYTES || clocks > MAX_CLOCKS {
                    return Err(invalid("DASH playback links exceed limit"));
                }
                self.bytes += bytes;
                self.clocks = clocks;
                entry.insert(target);
            }
        }
        Ok(id)
    }

    fn direct(&mut self, url: Url, clock: bool) -> Result<String, FetchError> {
        if url.as_str().len() > MAX_OPAQUE_URL {
            return Err(invalid("DASH playback link exceeds limit"));
        }
        let id = self.hash.hash_one((clock, url.as_str()));
        let target = if clock {
            Target::Clock(url)
        } else {
            Target::Media(url)
        };
        self.add(id, target)
    }
}

#[derive(Clone)]
struct Node {
    name: String,
    attrs: BTreeMap<String, String>,
    children: Vec<Self>,
    text: String,
}

impl Node {
    fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            attrs: BTreeMap::new(),
            children: Vec::new(),
            text: String::new(),
        }
    }

    fn write(&self, writer: &mut Writer<Vec<u8>>) -> Result<(), FetchError> {
        let mut element = BytesStart::new(&self.name);
        for (key, value) in &self.attrs {
            element.push_attribute((key.as_str(), value.as_str()));
        }
        if self.children.is_empty() {
            writer
                .write_event(Event::Empty(element))
                .map_err(|_| malformed())?;
        } else {
            writer
                .write_event(Event::Start(element))
                .map_err(|_| malformed())?;
            for child in &self.children {
                child.write(writer)?;
            }
            writer
                .write_event(Event::End(BytesEnd::new(&self.name)))
                .map_err(|_| malformed())?;
        }
        Ok(())
    }
}

fn malformed() -> FetchError {
    invalid("Unsupported Chromecast DASH manifest")
}

fn parse(body: &[u8]) -> Result<Node, FetchError> {
    super::dash::same_text_for_every_parser(body)?;
    let mut reader = NsReader::from_reader(body);
    let mut stack = Vec::<Node>::new();
    let mut root = None;
    let mut nodes = 0;
    let mut first = true;
    loop {
        let event = reader.read_event().map_err(|_| malformed())?;
        let leading = std::mem::take(&mut first);
        match event {
            Event::Decl(ref declaration)
                if leading && super::dash::declares_this_text(declaration, body) => {}
            Event::Start(ref element) | Event::Empty(ref element) => {
                nodes += 1;
                if nodes > MAX_NODES || stack.len() > 8 {
                    return Err(malformed());
                }
                let (namespace, name) = reader.resolver().resolve_element(element.name());
                match namespace {
                    ResolveResult::Unbound => {}
                    ResolveResult::Bound(namespace) if namespace.as_ref() == DASH_NS => {}
                    _ => return Err(malformed()),
                }
                // Program descriptions can carry provider links. They add
                // no playback data and the receiver does not need them.
                if stack.len() == 1 && name.as_ref() == "ProgramInformation" {
                    if matches!(event, Event::Start(_)) {
                        reader
                            .read_to_end(element.name())
                            .map_err(|_| malformed())?;
                    }
                    continue;
                }
                let mut node = Node::new(name.as_ref());
                for attribute in element.attributes() {
                    let attribute = attribute.map_err(|_| malformed())?;
                    let key = attribute.key.as_ref();
                    if key == "xmlns" || key.starts_with("xmlns:") {
                        continue;
                    }
                    let (namespace, local) = reader.resolver().resolve_attribute(attribute.key);
                    // Drop schema hints. The admitted receiver gets an
                    // ordinary MPD that needs no auxiliary XML resources.
                    match namespace {
                        ResolveResult::Unbound => {}
                        ResolveResult::Bound(ns)
                            if ns.as_ref() == "http://www.w3.org/2001/XMLSchema-instance"
                                && local.as_ref() == "schemaLocation" =>
                        {
                            continue;
                        }
                        _ => return Err(malformed()),
                    }

                    let value = attribute
                        .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                        .map_err(|_| malformed())?
                        .into_owned();
                    if !allowed_attribute(&node.name, key)
                        || value.len() > MAX_OPAQUE_URL
                        || !allowed_value(&node.name, key, &value)
                    {
                        return Err(malformed());
                    }
                    node.attrs.insert(key.to_owned(), value);
                }
                if matches!(event, Event::Start(_)) {
                    stack.push(node);
                } else {
                    append(node, &mut stack, &mut root)?;
                }
            }
            Event::End(_) => append(stack.pop().ok_or_else(malformed)?, &mut stack, &mut root)?,
            Event::Text(text) => {
                let value = text.as_ref();
                if let Some(node) = stack.last_mut().filter(|node| node.name == "BaseURL") {
                    node.text.push_str(value);
                } else if !value.trim().is_empty() {
                    return Err(malformed());
                }
            }
            Event::GeneralRef(reference) => {
                let node = stack
                    .last_mut()
                    .filter(|node| node.name == "BaseURL")
                    .ok_or_else(malformed)?;
                let reference = reference.as_ref();
                let entity = format!("&{reference};");
                node.text
                    .push_str(&quick_xml::escape::unescape(&entity).map_err(|_| malformed())?);
            }
            Event::Comment(_) => {}
            Event::Eof => break,
            _ => return Err(malformed()),
        }
    }
    if !stack.is_empty() {
        return Err(malformed());
    }
    root.ok_or_else(malformed)
}

fn append(node: Node, stack: &mut [Node], root: &mut Option<Node>) -> Result<(), FetchError> {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(node);
    } else if root.replace(node).is_some() {
        return Err(malformed());
    }
    Ok(())
}

fn allowed_attribute(name: &str, key: &str) -> bool {
    match name {
        "MPD" => matches!(
            key,
            "type"
                | "profiles"
                | "minBufferTime"
                | "mediaPresentationDuration"
                | "availabilityStartTime"
                | "availabilityEndTime"
                | "publishTime"
                | "minimumUpdatePeriod"
                | "timeShiftBufferDepth"
                | "suggestedPresentationDelay"
                | "maxSegmentDuration"
        ),
        "Period" => matches!(key, "id" | "start" | "duration"),
        "ServiceDescription" => key == "id",
        "AdaptationSet" | "Representation" => matches!(
            key,
            "id" | "group"
                | "bandwidth"
                | "codecs"
                | "contentType"
                | "mimeType"
                | "lang"
                | "width"
                | "height"
                | "maxWidth"
                | "maxHeight"
                | "minWidth"
                | "minHeight"
                | "frameRate"
                | "maxFrameRate"
                | "minFrameRate"
                | "sar"
                | "par"
                | "startWithSAP"
                | "segmentAlignment"
                | "bitstreamSwitching"
                | "subsegmentAlignment"
                | "audioSamplingRate"
                | "scanType"
        ),
        "SegmentTemplate" => matches!(
            key,
            "media"
                | "initialization"
                | "startNumber"
                | "duration"
                | "timescale"
                | "presentationTimeOffset"
        ),
        "S" => matches!(key, "t" | "d" | "r"),
        "UTCTiming" | "Role" | "AudioChannelConfiguration" => {
            matches!(key, "schemeIdUri" | "value")
        }
        _ => false,
    }
}

fn allowed_value(node: &str, key: &str, value: &str) -> bool {
    match (node, key) {
        ("MPD", "profiles")
        | ("SegmentTemplate", "initialization" | "media")
        | ("UTCTiming", "value") => true,
        (_, "id") => {
            !value.is_empty()
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
        }
        (_, "mimeType") => matches!(value, "audio/mp4" | "video/mp4"),
        (_, "schemeIdUri") => {
            value.starts_with("urn:")
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"-_:./".contains(&byte))
        }
        (_, "frameRate" | "maxFrameRate" | "minFrameRate" | "sar" | "par") => value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || b":/.".contains(&byte)),
        _ => value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.: ,+".contains(&byte)),
    }
}

fn digits(text: &str) -> Option<u64> {
    if text.is_empty() || text.len() > 20 || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

fn rewrite_root(
    root: &mut Node,
    base: &Url,
    prefix: &str,
    batch: &mut Batch<'_>,
) -> Result<(), FetchError> {
    if root.name != "MPD" {
        return Err(malformed());
    }
    let dynamic = match root.attrs.get("type").map(String::as_str) {
        None | Some("static") => false,
        Some("dynamic") => true,
        _ => return Err(malformed()),
    };
    // Resource-bearing XML attributes are rewritten or removed below.
    // Emit only the profiles and namespace this relay actually supports.
    root.attrs.insert("xmlns".into(), DASH_NS.to_owned());
    root.attrs.insert(
        "profiles".into(),
        "urn:mpeg:dash:profile:isoff-live:2011".into(),
    );
    let presentation = Presentation::new(root, dynamic)?;
    let mpd_url = base;
    let (base, template) = inheritance(root, base, None)?;
    let mut periods = 0;
    let mut state = RewriteState {
        prefix,
        batch,
        representations: 0,
        runs: 0,
    };
    for child in &mut root.children {
        match child.name.as_str() {
            "Period" if periods == 0 => {
                periods += 1;
                let presentation = presentation.with_period(child)?;
                rewrite_period(child, &base, template.as_ref(), &presentation, &mut state)?;
            }
            "ServiceDescription" if child.children.is_empty() => {}
            "UTCTiming" => {
                if !child.children.is_empty() {
                    return Err(malformed());
                }
                let value = child.attrs.get("value").ok_or_else(malformed)?;
                match child.attrs.get("schemeIdUri").map(String::as_str) {
                    Some("urn:mpeg:dash:utc:direct:2012" | "urn:mpeg:dash:utc:direct:2014") => {
                        chrono::DateTime::parse_from_rfc3339(value).map_err(|_| malformed())?;
                    }
                    Some(
                        "urn:mpeg:dash:utc:http-iso:2012"
                        | "urn:mpeg:dash:utc:http-iso:2014"
                        | "urn:mpeg:dash:utc:http-xsdate:2012"
                        | "urn:mpeg:dash:utc:http-xsdate:2014",
                    ) => {
                        let route = state.batch.direct(resolve_target(mpd_url, value)?, true)?;
                        child
                            .attrs
                            .insert("value".into(), format!("{prefix}{route}"));
                    }
                    _ => return Err(malformed()),
                }
            }
            _ => return Err(malformed()),
        }
    }
    if periods != 1 || state.representations == 0 {
        return Err(malformed());
    }
    Ok(())
}

fn inheritance(
    node: &mut Node,
    inherited_base: &Url,
    inherited_template: Option<&Node>,
) -> Result<(Url, Option<Node>), FetchError> {
    let mut base = None;
    let mut template = None;
    let mut children = Vec::with_capacity(node.children.len());
    for child in node.children.drain(..) {
        match child.name.as_str() {
            "BaseURL"
                if base.is_none() && child.children.is_empty() && !child.text.trim().is_empty() =>
            {
                base = Some(resolve_target(inherited_base, child.text.trim())?);
            }
            "SegmentTemplate" if template.is_none() => {
                template = Some(child);
            }
            "BaseURL" | "SegmentTemplate" => return Err(malformed()),
            _ => children.push(child),
        }
    }
    node.children = children;
    if let Some(template) = &mut template {
        if let Some(parent) = inherited_template {
            for (key, value) in &parent.attrs {
                template
                    .attrs
                    .entry(key.clone())
                    .or_insert_with(|| value.clone());
            }
            if template.children.is_empty() {
                template.children.clone_from(&parent.children);
            }
        }
    } else {
        template = inherited_template.cloned();
    }
    Ok((base.unwrap_or_else(|| inherited_base.clone()), template))
}

struct RewriteState<'a, 'b> {
    prefix: &'a str,
    batch: &'a mut Batch<'b>,
    representations: usize,
    runs: usize,
}

fn rewrite_period(
    node: &mut Node,
    base: &Url,
    template: Option<&Node>,
    presentation: &Presentation,
    state: &mut RewriteState<'_, '_>,
) -> Result<(), FetchError> {
    let (base, template) = inheritance(node, base, template)?;
    for set in &mut node.children {
        if set.name != "AdaptationSet" {
            return Err(malformed());
        }
        let (base, template) = inheritance(set, &base, template.as_ref())?;
        for child in &mut set.children {
            match child.name.as_str() {
                "Representation" => {
                    rewrite_representation(child, &base, template.as_ref(), presentation, state)?;
                }
                "Role" | "AudioChannelConfiguration" => descriptor(child)?,
                _ => return Err(malformed()),
            }
        }
    }
    Ok(())
}

fn descriptor(node: &Node) -> Result<(), FetchError> {
    let scheme = node.attrs.get("schemeIdUri").map(String::as_str);
    if !node.children.is_empty()
        || !matches!(
            scheme,
            Some(
                "urn:mpeg:dash:role:2011"
                    | "urn:mpeg:dash:23003:3:audio_channel_configuration:2011"
            )
        )
    {
        return Err(malformed());
    }
    Ok(())
}

fn rewrite_representation(
    node: &mut Node,
    base: &Url,
    template: Option<&Node>,
    presentation: &Presentation,
    state: &mut RewriteState<'_, '_>,
) -> Result<(), FetchError> {
    state.representations += 1;
    if state.representations > MAX_REPRESENTATIONS {
        return Err(malformed());
    }
    let (base, template) = inheritance(node, base, template)?;
    let mut template = template.ok_or_else(malformed)?;
    for child in &node.children {
        if child.name != "AudioChannelConfiguration" {
            return Err(malformed());
        }
        descriptor(child)?;
    }
    let id = node.attrs.get("id").map(String::as_str);
    let bandwidth = node
        .attrs
        .get("bandwidth")
        .map(String::as_str)
        .and_then(digits);
    let initial = template.attrs.get("initialization").ok_or_else(malformed)?;
    let (initial, field) = expand_template(initial, id, bandwidth)?;
    if field.is_some() {
        return Err(malformed());
    }
    let initial = state
        .batch
        .direct(resolve_target(&base, &initial)?, false)?;
    let media = template.attrs.get("media").ok_or_else(malformed)?;
    let (head, resolved) = expand_template(media, id, bandwidth)?;
    let (field, width, tail) = resolved.ok_or_else(malformed)?;
    let segment = SegmentTemplate {
        head,
        tail,
        field,
        width,
    };
    let window = window(&template, presentation, field)?;
    let (first, last) = {
        let bounds = window.bounds(Instant::now()).ok_or_else(malformed)?;
        state.runs += bounds.runs.len();
        if state.runs > MAX_NODES {
            return Err(malformed());
        }
        bounds.limits(field).ok_or_else(malformed)?
    };
    let origin = resolve_target(&base, &segment.expand(first))?.origin();
    for sample in [first, last] {
        let url = resolve_target(&base, &segment.expand(sample))?;
        if url.as_str().len() > MAX_OPAQUE_URL || url.origin() != origin {
            return Err(malformed());
        }
    }
    let identity = state.batch.hash.hash_one((
        base.as_str(),
        &segment.head,
        &segment.tail,
        width,
        field.placeholder(),
        id,
        state.representations,
    ));
    let media = state.batch.add(
        identity,
        Target::Segments(Box::new(SegmentRoute {
            base,
            template: segment,
            origin,
            window,
        })),
    )?;
    template.attrs.insert(
        "initialization".into(),
        format!("{}{}", state.prefix, initial),
    );
    template.attrs.insert(
        "media".into(),
        format!("{}{media}/{}.m4s", state.prefix, field.placeholder()),
    );
    node.children.push(template);
    Ok(())
}

impl Field {
    fn placeholder(self) -> &'static str {
        match self {
            Self::Number => "$Number$",
            Self::Time => "$Time$",
        }
    }
}

impl SegmentTemplate {
    fn expand(&self, value: u64) -> String {
        format!(
            "{}{:0width$}{}",
            self.head,
            value,
            self.tail,
            width = self.width
        )
    }
}

type VariablePart = (Field, usize, String);

fn expand_template(
    source: &str,
    representation: Option<&str>,
    bandwidth: Option<u64>,
) -> Result<(String, Option<VariablePart>), FetchError> {
    let mut head = String::new();
    let mut tail = String::new();
    let mut field = None;
    let mut remainder = source;
    while let Some((literal, after)) = remainder.split_once('$') {
        let output = if field.is_some() {
            &mut tail
        } else {
            &mut head
        };
        output.push_str(literal);
        let (name, rest) = after.split_once('$').ok_or_else(malformed)?;
        remainder = rest;
        let (name, width) = match name.split_once('%') {
            None => (name, 0),
            Some((name, "d")) => (name, 0),
            Some((name, format)) => {
                let width = format
                    .strip_prefix('0')
                    .and_then(|format| format.strip_suffix('d'))
                    .and_then(digits)
                    .filter(|width| (1..=20).contains(width))
                    .ok_or_else(malformed)?;
                (name, usize::try_from(width).map_err(|_| malformed())?)
            }
        };
        match name {
            "" if width == 0 => output.push('$'),
            "RepresentationID" if width == 0 => {
                output.push_str(representation.ok_or_else(malformed)?)
            }
            "Bandwidth" => {
                output.push_str(&format!("{:0width$}", bandwidth.ok_or_else(malformed)?))
            }
            "Number" if field.is_none() => field = Some((Field::Number, width)),
            "Time" if field.is_none() => field = Some((Field::Time, width)),
            _ => return Err(malformed()),
        }
    }
    if let Some((field, width)) = field {
        tail.push_str(remainder);
        Ok((head, Some((field, width, tail))))
    } else {
        head.push_str(remainder);
        Ok((head, None))
    }
}

#[derive(Clone)]
struct Presentation {
    observed_at: Instant,
    live_age: Option<Duration>,
    time_shift: Option<Duration>,
    duration: Option<Duration>,
}

impl Presentation {
    fn new(root: &Node, dynamic: bool) -> Result<Self, FetchError> {
        let live_age = if dynamic {
            let start = root
                .attrs
                .get("availabilityStartTime")
                .ok_or_else(malformed)?;
            let start = chrono::DateTime::parse_from_rfc3339(start).map_err(|_| malformed())?;
            let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
            Some(
                now.signed_duration_since(start)
                    .to_std()
                    .map_err(|_| malformed())?,
            )
        } else {
            None
        };
        Ok(Self {
            observed_at: Instant::now(),
            live_age,
            time_shift: duration(root, "timeShiftBufferDepth")?,
            duration: duration(root, "mediaPresentationDuration")?,
        })
    }

    fn with_period(&self, period: &Node) -> Result<Self, FetchError> {
        let start = duration(period, "start")?.unwrap_or_default();
        let mut presentation = self.clone();
        if let Some(age) = self.live_age {
            presentation.live_age = Some(age.checked_sub(start).ok_or_else(malformed)?);
        }
        presentation.duration = duration(period, "duration")?.or_else(|| {
            self.duration
                .and_then(|duration| duration.checked_sub(start))
        });
        Ok(presentation)
    }
}

fn duration(node: &Node, name: &str) -> Result<Option<Duration>, FetchError> {
    node.attrs
        .get(name)
        .map(|value| super::dash::parse_duration(value).ok_or_else(malformed))
        .transpose()
}

fn number(node: &Node, name: &str, default: u64) -> Result<u64, FetchError> {
    node.attrs
        .get(name)
        .map_or(Ok(default), |text| digits(text).ok_or_else(malformed))
}

fn window(
    template: &Node,
    presentation: &Presentation,
    field: Field,
) -> Result<Availability, FetchError> {
    let first = number(template, "startNumber", 1)?;
    let mut window = Window {
        first_number: first,
        runs: Vec::new(),
    };
    let timescale = number(template, "timescale", 1)?;
    if !(1..=1_000_000_000).contains(&timescale) {
        return Err(malformed());
    }
    match template.children.as_slice() {
        [timeline] if timeline.name == "SegmentTimeline" => {
            let mut end = 0_u64;
            let mut segments = 0;
            for entry in &timeline.children {
                if entry.name != "S" || !entry.children.is_empty() {
                    return Err(malformed());
                }
                let start = number(entry, "t", end)?;
                let delta = number(entry, "d", 0)?;
                let count = number(entry, "r", 0)?
                    .checked_add(1)
                    .ok_or_else(malformed)?;
                if delta == 0 || start < end || count > MAX_SEGMENTS - segments {
                    return Err(malformed());
                }
                end = delta
                    .checked_mul(count)
                    .and_then(|length| start.checked_add(length))
                    .ok_or_else(malformed)?;
                segments += count;
                window.runs.push(Run {
                    start,
                    delta,
                    count,
                });
            }
            if segments == 0 || first.checked_add(segments).is_none() {
                return Err(malformed());
            }
        }
        [] => {
            let delta = number(template, "duration", 0)?;
            if delta == 0 {
                return Err(malformed());
            }
            // The supported duration-only Time profile uses zero offset.
            // Receivers differ on the Time substitution for a nonzero PTO.
            if field == Field::Time && number(template, "presentationTimeOffset", 0)? != 0 {
                return Err(malformed());
            }
            if let Some(age) = presentation.live_age {
                return Ok(Availability::Live(LiveDuration {
                    observed_at: presentation.observed_at,
                    observed_age: age,
                    depth: presentation.time_shift.ok_or_else(malformed)?,
                    duration: presentation.duration,
                    timescale,
                    delta,
                    first,
                }));
            }
            let duration = presentation.duration.ok_or_else(malformed)?;
            let count = segment_count(duration, timescale, delta).ok_or_else(malformed)?;
            window = duration_window(first, 0, count, delta).ok_or_else(malformed)?;
        }
        _ => return Err(malformed()),
    }
    Ok(Availability::Listed(window))
}

impl Window {
    fn limits(&self, field: Field) -> Option<(u64, u64)> {
        match field {
            Field::Number => {
                let count: u64 = self.runs.iter().map(|run| run.count).sum();
                Some((
                    self.first_number,
                    self.first_number.checked_add(count.checked_sub(1)?)?,
                ))
            }
            Field::Time => {
                let last = self.runs.last()?;
                Some((
                    self.runs.first()?.start,
                    last.start
                        .checked_add(last.delta.checked_mul(last.count.checked_sub(1)?)?)?,
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(window: u64) -> String {
        format!(
            r#"<MPD><Period><AdaptationSet>
            <SegmentTemplate initialization="init.mp4" media="number-$Number$.m4s?window={window}" startNumber="{window}">
                <SegmentTimeline><S t="10" d="20" r="2"/></SegmentTimeline>
            </SegmentTemplate>
            <Representation id="v" bandwidth="7000"/>
        </AdaptationSet></Period></MPD>"#
        )
    }

    fn request_path(manifest: &[u8], prefix: &str, number: u64) -> String {
        let manifest = std::str::from_utf8(manifest).unwrap();
        let (_, media) = manifest.split_once(" media=\"").unwrap();
        let (media, _) = media.split_once('"').unwrap();
        media
            .strip_prefix(prefix)
            .unwrap()
            .replace("$Number$", &number.to_string())
    }

    #[test]
    fn fresh_snapshots_keep_bounded_grace_for_the_prior_window() {
        let prefix = "http://localhost/cap/";
        let upstream = Url::parse("https://origin.test/index.mpd").unwrap();
        let mut routes = Routes::default();
        let first = routes
            .rewrite(snapshot(3).as_bytes(), &upstream, prefix)
            .unwrap();
        let url = request_path(&first, prefix, 3);
        assert_eq!(routes.lookup(&url).unwrap().0.query(), Some("window=3"));
        assert!(routes.lookup(&request_path(&first, prefix, 6)).is_none());
        for window in 4..=6 {
            routes
                .rewrite(snapshot(window).as_bytes(), &upstream, prefix)
                .unwrap();
        }
        assert!(routes.lookup(&url).is_some());
        assert_eq!(routes.snapshots.len(), MAX_SNAPSHOTS);
        let later = Instant::now() + GRACE + Duration::from_secs(1);
        routes.expire(later);
        assert!(routes.lookup(&url).is_none());
        assert_eq!(routes.snapshots.len(), 1);
    }

    #[test]
    fn out_of_order_root_completions_cannot_change_the_newest_routes() {
        let prefix = "http://localhost/cap/";
        let upstream = Url::parse("https://origin.test/index.mpd").unwrap();
        let mut routes = Routes::default();
        let body = snapshot(3);
        let latest = routes
            .rewrite_root(4, body.as_bytes(), &upstream, prefix)
            .unwrap()
            .unwrap();
        // The same snapshot still advances the completion watermark.
        assert_eq!(
            routes
                .rewrite_root(6, body.as_bytes(), &upstream, prefix)
                .unwrap()
                .unwrap(),
            latest
        );
        assert!(
            routes
                .rewrite_root(5, snapshot(5).as_bytes(), &upstream, prefix)
                .is_none()
        );
        assert!(
            routes
                .rewrite_root(2, b"<invalid/>", &upstream, prefix)
                .is_none()
        );
        assert!(!routes.reject_root(3));
        assert_eq!(routes.snapshots.len(), 1);
        assert!(routes.snapshots[0].replaced.is_none());
        assert!(routes.lookup(&request_path(&latest, prefix, 3)).is_some());

        let preview = routes
            .preview_root(snapshot(7).as_bytes(), &upstream, prefix)
            .unwrap();
        assert!(routes.lookup(&request_path(&preview, prefix, 7)).is_none());
        assert!(routes.snapshots[0].replaced.is_none());
        assert_eq!(routes.completed_root, 6);

        assert!(routes.reject_root(8));
        routes.expire(Instant::now() + GRACE + Duration::from_secs(1));
        assert!(
            routes
                .rewrite_root(7, body.as_bytes(), &upstream, prefix)
                .is_none()
        );
        assert!(routes.snapshots.is_empty());
        let next = routes
            .rewrite_root(9, snapshot(9).as_bytes(), &upstream, prefix)
            .unwrap()
            .unwrap();
        assert!(routes.lookup(&request_path(&next, prefix, 9)).is_some());
    }

    #[test]
    fn fractional_duration_keeps_the_overlapping_final_segment_only() {
        let upstream = Url::parse("https://origin.test/index.mpd").unwrap();
        let prefix = "http://localhost/cap/";
        let now = Instant::now();
        for (seconds, last) in [("6.5", 4), ("6", 3)] {
            let mut routes = Routes::default();
            let body = format!(
                r#"<MPD mediaPresentationDuration="PT{seconds}S"><Period><AdaptationSet>
                <SegmentTemplate initialization="init.mp4" media="part-$Number$.m4s" duration="2"/>
                <Representation id="v" bandwidth="7000"/>
                </AdaptationSet></Period></MPD>"#
            );
            let manifest = routes.rewrite(body.as_bytes(), &upstream, prefix).unwrap();
            assert!(
                routes
                    .lookup(&request_path(&manifest, prefix, last))
                    .is_some()
            );
            assert!(
                routes
                    .lookup(&request_path(&manifest, prefix, last + 1))
                    .is_none()
            );

            let live = LiveDuration {
                observed_at: now,
                observed_age: Duration::from_secs(10),
                depth: Duration::from_secs(10),
                duration: super::super::dash::parse_duration(&format!("PT{seconds}S")),
                timescale: 1,
                delta: 2,
                first: 1,
            };
            let window = live.window(now).unwrap();
            assert!(window.contains(Field::Number, last));
            assert!(!window.contains(Field::Number, last + 1));
        }
    }

    #[test]
    fn resolved_route_bytes_and_distinct_clocks_are_bounded() {
        let hash = RandomState::new();
        let mut batch = Batch {
            hash: &hash,
            routes: HashMap::new(),
            bytes: 0,
            clocks: 0,
        };
        let base = Url::parse(&format!(
            "https://origin.test/{}/index.mpd",
            "a".repeat(15_000)
        ))
        .unwrap();
        let url = base.join("p000.m4s").unwrap();
        let limit = MAX_SNAPSHOT_BYTES / url.as_str().len();
        for number in 0..limit {
            let url = base.join(&format!("p{number:03}.m4s")).unwrap();
            batch.direct(url, false).unwrap();
        }
        batch.direct(url, false).unwrap();
        assert_eq!(batch.routes.len(), limit);
        assert!(
            batch
                .direct(base.join("overflow.m4s").unwrap(), false)
                .is_err()
        );
        assert_eq!(batch.routes.len(), limit);

        let mut batch = Batch {
            hash: &hash,
            routes: HashMap::new(),
            bytes: 0,
            clocks: 0,
        };
        for number in 0..MAX_CLOCKS {
            let url = base.join(&format!("clock{number}")).unwrap();
            batch.direct(url.clone(), true).unwrap();
            batch.direct(url, true).unwrap();
        }
        assert!(
            batch
                .direct(base.join("overflow-clock").unwrap(), true)
                .is_err()
        );
        assert_eq!(batch.routes.len(), MAX_CLOCKS);
    }

    #[test]
    fn time_templates_accept_only_advertised_ticks() {
        let prefix = "http://localhost/cap/";
        let upstream = Url::parse("https://origin.test/index.mpd").unwrap();
        let mut routes = Routes::default();
        let mpd = snapshot(1).replace("$Number$", "$Time%06d$");
        let output = routes.rewrite(mpd.as_bytes(), &upstream, prefix).unwrap();
        let path = request_path(&output, prefix, 0);
        let first = path.replace("$Time$", "10");
        assert!(
            routes
                .lookup(&first)
                .unwrap()
                .0
                .path()
                .ends_with("number-000010.m4s")
        );
        for invalid in ["11", "70", "999999999999999999999", "../other"] {
            assert!(routes.lookup(&path.replace("$Time$", invalid)).is_none());
        }
    }

    #[test]
    fn duration_live_availability_advances_without_an_mpd_reload() {
        let now = Instant::now();
        let availability = Availability::Live(LiveDuration {
            observed_at: now,
            observed_age: Duration::from_secs(12),
            depth: Duration::from_secs(6),
            duration: None,
            timescale: 1000,
            delta: 2000,
            first: 1,
        });
        let before = availability.bounds(now).unwrap();
        assert!(before.contains(Field::Number, 4));
        assert!(!before.contains(Field::Number, 7));
        let after = availability.bounds(now + Duration::from_secs(2)).unwrap();
        assert!(!after.contains(Field::Number, 4));
        assert!(after.contains(Field::Number, 7));
        assert!(after.contains(Field::Time, 12000));
        assert!(!after.contains(Field::Time, 14000));
    }

    #[test]
    fn retired_duration_alias_does_not_admit_new_segments_during_grace() {
        let now = Instant::now();
        let replaced = now - Duration::from_secs(4);
        let mut routes = Routes::default();
        let base = Url::parse("https://origin.test/index.mpd").unwrap();
        routes.snapshots.push_back(Snapshot {
            routes: HashMap::from([(
                "generated".into(),
                Target::Segments(Box::new(SegmentRoute {
                    origin: base.origin(),
                    base,
                    template: SegmentTemplate {
                        head: "part-".into(),
                        tail: ".m4s".into(),
                        width: 0,
                        field: Field::Number,
                    },
                    window: Availability::Live(LiveDuration {
                        observed_at: replaced,
                        observed_age: Duration::from_secs(12),
                        depth: Duration::from_secs(6),
                        duration: None,
                        timescale: 1000,
                        delta: 2000,
                        first: 1,
                    }),
                })),
            )]),
            replaced: Some(replaced),
        });
        assert!(routes.lookup("generated/4.m4s").is_some());
        assert!(routes.lookup("generated/7.m4s").is_none());
    }

    #[test]
    fn same_resource_templates_keep_separate_representation_windows() {
        let prefix = "http://localhost/cap/";
        let upstream = Url::parse("https://origin.test/index.mpd").unwrap();
        let mut routes = Routes::default();
        let mpd = snapshot(1).replace(
            r#"<Representation id="v" bandwidth="7000"/>"#,
            r#"<Representation id="v" bandwidth="7000"/>
               <Representation id="v2" bandwidth="9000">
                  <SegmentTemplate startNumber="10"/>
               </Representation>"#,
        );
        let bytes = routes.rewrite(mpd.as_bytes(), &upstream, prefix).unwrap();
        let manifest = String::from_utf8(bytes).unwrap();
        let aliases: Vec<_> = manifest
            .split(" media=\"")
            .skip(1)
            .map(|tail| {
                tail.split_once('"')
                    .unwrap()
                    .0
                    .strip_prefix(prefix)
                    .unwrap()
            })
            .collect();
        assert_eq!(aliases.len(), 2);
        assert_ne!(aliases[0], aliases[1]);
        assert!(
            routes
                .lookup(&aliases[0].replace("$Number$", "1"))
                .is_some()
        );
        assert!(
            routes
                .lookup(&aliases[0].replace("$Number$", "10"))
                .is_none()
        );
        assert!(
            routes
                .lookup(&aliases[1].replace("$Number$", "10"))
                .is_some()
        );
    }

    #[test]
    fn refuses_receiver_features_that_can_fetch_other_urls() {
        let prefix = "http://localhost/cap/";
        let upstream = Url::parse("https://origin.test/index.mpd").unwrap();
        for directive in [
            r#"<Location>https://other.test/manifest.mpd</Location>"#,
            r#"<PatchLocation>https://other.test/manifest.patch</PatchLocation>"#,
            r#"<ContentSteering defaultServiceLocation="alternate">https://other.test/</ContentSteering>"#,
            r#"<ContentProtection schemeIdUri="urn:uuid:generated"/>"#,
            r#"<Period xmlns:xlink="http://www.w3.org/1999/xlink" xlink:href="https://other.test/period"/>"#,
        ] {
            let mpd = snapshot(1).replace("</MPD>", &format!("{directive}</MPD>"));
            let mut routes = Routes::default();
            assert!(routes.rewrite(mpd.as_bytes(), &upstream, prefix).is_err());
            assert!(routes.snapshots.is_empty());
        }
    }
}
