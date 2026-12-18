//! The work ledger's hooks leave the shipped build as it was.
//!
//! Production code takes work-ledger tokens at its queue points
//! (`iptv_import::work_ledger`). Only test builds turn on the `work-ledger`
//! feature; without it every hook must compile to the code that was there
//! before. Clippy, the tests and `cargo tree` cannot see a hook that keeps
//! its test-build form in the shipped build, so this check reads the source:
//!
//! - `NetClient::fetch` and `fetch_stream` stay `async fn` without the
//!   feature; their `fn -> impl Future` form, which `#[track_caller]` needs
//!   to name the calling line, exists only under `cfg(feature)`.
//! - Every `#[track_caller]` in the shipped code of iptv-import (the ledger
//!   itself), iptv-app, iptv-runtime and iptv-net is
//!   `#[cfg_attr(feature = "work-ledger", track_caller)]`, or bare only on
//!   an item that is itself gated on the feature.
//! - iptv-runtime's `ledger::tracked_*` helpers hand back their input
//!   unchanged without the feature.
//!
//! What this scan does not read is bounded by the zero-size guard: a hook
//! that calls the ledger directly, such as `work_ledger::track_job` in
//! `host::background`, wraps its work in a closure that holds a token and a
//! `running()` guard, both zero-sized without the feature, so that wrapper
//! adds no data and its calls are empty.
//!
//! The other two guards: a `const` assertion in `work_ledger.rs` keeps every
//! ledger handle zero-sized without the feature, and
//! `tools/ci/shipped-features.py` fails if the release recipe or a shipped
//! build's feature graph turns the ledger on.

use super::*;

/// What `"work-ledger"` reads as once scanned: the lexer drops the text of
/// string literals, so the feature's name is swapped for a word first.
const LEDGER: &str = "WORK_LEDGER_FEATURE";
const FEATURE_ON: &str = "cfg(feature=WORK_LEDGER_FEATURE)";
const FEATURE_OFF: &str = "cfg(not(feature=WORK_LEDGER_FEATURE))";
const GATED_TRACK_CALLER: &str = "cfg_attr(feature=WORK_LEDGER_FEATURE,track_caller)";

/// `text` as written in the source, for a message.
fn shown(text: &str) -> String {
    text.replace(LEDGER, "\"work-ledger\"")
}

/// A `fn` item with the outer attributes written directly above it.
#[derive(Debug)]
struct Item<'a> {
    name: &'a str,
    /// Each attribute's tokens inside `#[..]`, joined without spaces.
    attributes: Vec<String>,
    is_async: bool,
    line: usize,
    /// The token span of its body, braces excluded (empty for none).
    body: (usize, usize),
}

impl Item<'_> {
    fn has(&self, attribute: &str) -> bool {
        self.attributes.iter().any(|written| written == attribute)
    }
}

/// The shipped part of `source` with the feature's name swapped for
/// [`LEDGER`], ready for [`rust_tokens`] (which skips comments and keeps
/// strings and chars from unbalancing brackets).
fn ledger_code(source: &str) -> String {
    shipped_in_place(source).replace("\"work-ledger\"", LEDGER)
}

/// Every `fn` item in `tokens[from..to]` (tokens of `code`), with its outer
/// attributes.
fn fn_items_with_attributes<'a>(
    code: &str,
    tokens: &[&'a str],
    from: usize,
    to: usize,
) -> Vec<Item<'a>> {
    let token = |at: usize| tokens.get(at).copied().unwrap_or("");
    let line = |at: usize| {
        let offset = (tokens[at].as_ptr() as usize).saturating_sub(code.as_ptr() as usize);
        code[..offset.min(code.len())].matches('\n').count() + 1
    };
    let mut items = Vec::new();
    let mut attributes = Vec::new();
    let mut at = from;
    while at < to {
        if token(at) == "#" && token(at + 1) == "[" {
            let mut depth = 0usize;
            let mut end = at + 1;
            while end < to {
                match token(end) {
                    "[" | "(" | "{" => depth += 1,
                    "]" | ")" | "}" => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                end += 1;
            }
            attributes.push(tokens[at + 2..end].concat());
            at = end + 1;
            continue;
        }
        // Visibility and qualifiers between the attributes and `fn`.
        let mut next = at;
        if token(next) == "pub" {
            next += 1;
            if token(next) == "(" {
                while next < to && token(next) != ")" {
                    next += 1;
                }
                next += 1;
            }
        }
        let mut is_async = false;
        while matches!(token(next), "const" | "async" | "unsafe") {
            is_async |= token(next) == "async";
            next += 1;
        }
        if token(next) == "fn" && token(next + 1).chars().next().is_some_and(is_word) {
            let mut open = next + 2;
            while open < to && !matches!(token(open), "{" | ";") {
                open += 1;
            }
            let body = if token(open) == "{" {
                let mut depth = 0usize;
                let mut close = open;
                while close < to {
                    match token(close) {
                        "{" => depth += 1,
                        "}" => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    close += 1;
                }
                (open + 1, close)
            } else {
                (open, open)
            };
            items.push(Item {
                name: token(next + 1),
                attributes: std::mem::take(&mut attributes),
                is_async,
                line: line(next),
                body,
            });
            at = next + 2;
            continue;
        }
        attributes.clear();
        at += 1;
    }
    items
}

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(relative: &str) -> String {
    std::fs::read_to_string(workspace().join(relative)).unwrap()
}

/// What breaks rule (a) in `source` (iptv-net's `client.rs`).
fn fetch_form_problems(source: &str) -> Vec<String> {
    let code = ledger_code(source);
    let tokens = rust_tokens(&code);
    let Some(open) = tokens
        .windows(3)
        .position(|window| window == ["impl", "NetClient", "{"])
        .map(|at| at + 2)
    else {
        return vec!["no `impl NetClient {` block".into()];
    };
    let close = group_end(&tokens, open);
    let items = fn_items_with_attributes(&code, &tokens, open + 1, close);
    let mut problems = Vec::new();
    for name in ["fetch", "fetch_stream"] {
        let of_name: Vec<_> = items.iter().filter(|item| item.name == name).collect();
        let off = of_name
            .iter()
            .filter(|item| item.is_async && item.has(FEATURE_OFF))
            .count();
        if off != 1 {
            problems.push(format!(
                "NetClient::{name}: {off} `async fn` under `#[{}]`, want exactly one",
                shown(FEATURE_OFF)
            ));
        }
        for item in &of_name {
            let feature_off_async = item.is_async && item.has(FEATURE_OFF);
            if !feature_off_async && !item.has(FEATURE_ON) {
                problems.push(format!(
                    "line {}: NetClient::{name} is compiled without the feature but is not \
                     the `async fn` under `#[{}]` (attributes {:?})",
                    item.line,
                    shown(FEATURE_OFF),
                    shown(&item.attributes.join(" "))
                ));
            }
        }
    }
    problems
}

/// What breaks rule (b) in `source`: a `track_caller` that a build without
/// the feature compiles.
fn track_caller_problems(file: &str, source: &str) -> Vec<String> {
    let code = ledger_code(source);
    let tokens = rust_tokens(&code);
    let mut problems = Vec::new();
    for item in fn_items_with_attributes(&code, &tokens, 0, tokens.len()) {
        for attribute in &item.attributes {
            if !attribute.contains("track_caller") || attribute == GATED_TRACK_CALLER {
                continue;
            }
            if attribute == "track_caller" && item.has(FEATURE_ON) {
                continue;
            }
            problems.push(format!(
                "{file}:{}: `fn {}` has `#[{}]`; write `#[{}]` (or gate the whole item with \
                 `#[{}]`)",
                item.line,
                item.name,
                shown(attribute),
                shown(GATED_TRACK_CALLER),
                shown(FEATURE_ON)
            ));
        }
    }
    problems
}

/// What breaks rule (c) in `source` (iptv-runtime's `ledger.rs`): each
/// `tracked_*` helper is `if cfg!(feature = "work-ledger") { .. } else {
/// <its last parameter> }`. Also returns how many helpers it read.
fn tracked_helper_problems(source: &str) -> (usize, Vec<String>) {
    let code = ledger_code(source);
    let all = rust_tokens(&code);
    let mut problems = Vec::new();
    let mut read = 0;
    for item in fn_items_with_attributes(&code, &all, 0, all.len()) {
        if !item.name.starts_with("tracked_") {
            continue;
        }
        read += 1;
        let Some(params) = fn_items(&all)
            .into_iter()
            .find(|found| found.body == item.body)
            .map(|found| found.params)
        else {
            problems.push(format!("line {}: cannot read `{}`", item.line, item.name));
            continue;
        };
        let body = &all[item.body.0..item.body.1];
        let head = ["if", "cfg", "!", "(", "feature", "=", LEDGER, ")", "{"];
        let input = params.last().copied().unwrap_or("_");
        let shaped = body.starts_with(&head) && {
            let then_end = group_end(body, head.len() - 1);
            body.get(then_end + 1..) == Some(&["else", "{", input, "}"][..])
        };
        if !shaped {
            problems.push(format!(
                "line {}: `{}` must be `if cfg!(feature = \"work-ledger\") {{ .. }} else {{ \
                 {input} }}`, so a build without the feature hands back `{input}` unchanged",
                item.line, item.name
            ));
        }
    }
    (read, problems)
}

/// The shipped sources of the crates that hold ledger hooks.
fn hooked_crate_sources() -> Vec<(String, String)> {
    let workspace = workspace();
    let mut found = Vec::new();
    for krate in ["iptv-import", "iptv-app", "iptv-runtime", "iptv-net"] {
        let mut files = Vec::new();
        sources(
            &workspace.join("crates").join(krate).join("src"),
            &mut files,
        );
        files.sort_unstable();
        for file in files {
            let name = file_name(&workspace, &file);
            if spawns::is_test_source(&name) {
                continue;
            }
            found.push((name, std::fs::read_to_string(&file).unwrap()));
        }
    }
    found
}

#[test]
fn net_client_fetch_stays_an_async_fn_without_the_work_ledger() {
    let problems = fetch_form_problems(&read("crates/iptv-net/src/client.rs"));
    assert!(
        problems.is_empty(),
        "without the `work-ledger` feature, `NetClient::fetch` and `fetch_stream` must be the \
         plain `async fn`s; the `fn -> impl Future` form with `#[track_caller]` is for the \
         ledger only: {problems:#?}"
    );
}

#[test]
fn track_caller_in_hooked_crates_is_gated_on_the_work_ledger() {
    let sources = hooked_crate_sources();
    let gated = sources
        .iter()
        .map(|(_, source)| source.matches(GATED_TRACK_CALLER_WRITTEN).count())
        .sum::<usize>();
    assert!(
        gated >= 10,
        "found only {gated} gated `track_caller`s; is the scan blind?"
    );
    let problems: Vec<String> = sources
        .iter()
        .flat_map(|(file, source)| track_caller_problems(file, source))
        .collect();
    assert!(
        problems.is_empty(),
        "`#[track_caller]` changes a function in the shipped build; the ledger's hooks gate it \
         on the feature: {problems:#?}"
    );
}

/// How the gated form is written in the source, for the blindness check.
const GATED_TRACK_CALLER_WRITTEN: &str = "#[cfg_attr(feature = \"work-ledger\", track_caller)]";

#[test]
fn runtime_tracked_helpers_hand_back_their_input_without_the_work_ledger() {
    let (read_helpers, problems) =
        tracked_helper_problems(&read("crates/iptv-runtime/src/ledger.rs"));
    assert!(
        read_helpers >= 2,
        "read only {read_helpers} `tracked_*` helpers"
    );
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn the_ledger_guards_catch_what_they_claim_to() {
    let net = "impl NetClient {\n\
        #[cfg(not(feature = \"work-ledger\"))]\n\
        pub async fn fetch(&self) -> R { self.body().await }\n\
        #[cfg(feature = \"work-ledger\")]\n\
        #[track_caller]\n\
        pub fn fetch(&self) -> impl Future<Output = R> + '_ { async move { 1 } }\n\
        #[cfg(not(feature = \"work-ledger\"))]\n\
        pub async fn fetch_stream(&self) -> R { 1 }\n\
        }\n\
        impl Fetch for NetClient { fn fetch(&self) -> impl Future { 1 } }\n";
    assert_eq!(fetch_form_problems(net), Vec::<String>::new());
    // The reviewer's mutation: the split removed, the ledger form kept.
    let unsplit = net
        .replacen("#[cfg(not(feature = \"work-ledger\"))]\n", "", 1)
        .replacen(
            "pub async fn fetch(&self) -> R { self.body().await }\n",
            "",
            1,
        )
        .replacen("#[cfg(feature = \"work-ledger\")]\n", "", 1);
    assert_eq!(fetch_form_problems(&unsplit).len(), 2, "{unsplit}");
    // The feature-off form made a plain `fn`.
    let not_async = net.replacen("pub async fn fetch_stream", "pub fn fetch_stream", 1);
    assert_eq!(fetch_form_problems(&not_async).len(), 2);

    let gated = "#[cfg_attr(feature = \"work-ledger\", track_caller)]\npub fn background() {}\n";
    assert!(track_caller_problems("f.rs", gated).is_empty());
    let bare = "/// Doc.\n#[track_caller]\npub(crate) fn background() {}\n";
    assert_eq!(track_caller_problems("f.rs", bare).len(), 1);
    let other_cfg = "#[cfg_attr(not(feature = \"work-ledger\"), track_caller)]\nfn a() {}\n";
    assert_eq!(track_caller_problems("f.rs", other_cfg).len(), 1);
    let item_gated = "#[cfg(feature = \"work-ledger\")]\n#[track_caller]\npub fn fetch() {}\n";
    assert!(track_caller_problems("f.rs", item_gated).is_empty());
    let in_test = "#[cfg(test)]\nmod tests {\n    #[track_caller]\n    fn check() {}\n}\n";
    assert!(track_caller_problems("f.rs", in_test).is_empty());
    let commented = "// #[track_caller]\nfn a() {}\n";
    assert!(track_caller_problems("f.rs", commented).is_empty());

    let helper = "pub(crate) fn tracked_job(token: Token, job: Job) -> Job {\n\
        if cfg!(feature = \"work-ledger\") { Box::new(track(token, job)) } else { job }\n}\n";
    assert_eq!(tracked_helper_problems(helper), (1, Vec::new()));
    let wrapped = helper.replace("else { job }", "else { Box::new(track(token, job)) }");
    assert_eq!(tracked_helper_problems(&wrapped).1.len(), 1);
    let always = "fn tracked_job(token: Token, job: Job) -> Job { Box::new(track(token, job)) }\n";
    assert_eq!(tracked_helper_problems(always).1.len(), 1);
}
