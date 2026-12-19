//! "Try once, Back a fixed number of times" helpers in the scenarios
//! (`docs/test-stability.md` category 4). A helper that probes the screen
//! once and, when the target is hidden, presses Back again without waiting
//! for the screen to answer the last Back acts on a screen the app is still
//! changing (a video being handed over to Live TV) and overshoots. The
//! approved forms are `AppHeadlessExt::back_until_pressed` and
//! `AppHeadlessExt::back_until` (`headless.rs`), which wait for the screen
//! to change after every Back.
//!
//! Keys are `<file relative to tests/app>::<fn>` and a shape, listed in
//! `architecture-data/press-probes.tsv`. A row may go, never come: a new
//! site fails, and `IPTV_ARCHITECTURE_BLESS=1` only removes rows.
//!
//! What it reads: the tokens of every `fn` in `tests/app/**` (the
//! architecture sources aside). The shapes:
//! - `probe-branch`: a `.back()` call in the failure branch of a press
//!   probe. A probe is a `.press(..)`, `.press_now(..)` or other `.<x>_now(..)`
//!   method call whose result is tested: `.is_err()` (the `if` block is the
//!   failure branch), `.is_ok()` (the `else` block is), `if let Err(..) =`
//!   (the block), `if let Ok(..) =` (the `else`), or `match` (its `Err` arm).
//! - `probe-loop`: a `for`, `while` or `loop` whose body presses Back and
//!   leaves (`break` or `return`) from an `if` whose condition tests a probe
//!   for success (`.is_ok()`, `let Ok`), or a `while` whose condition tests
//!   one for failure.
//! - `back-back`: two `.back()` calls with nothing between them that waits
//!   or acts: no call named `wait*`, `run_until*`, `back_until*`, no input
//!   method (`ACTIONS`), and no helper handed the app as a value
//!   (`close_menu(app)`; `step(app.back())` hands it nothing):
//!   one defined in the same file ends the run only if its own body waits
//!   or acts (one level deep), one defined elsewhere always does. A helper
//!   handed only the screen (`preview(app.screen())`) reads. In a loop the
//!   run wraps from the last Back of the body to its first. Reads of the
//!   screen (`matches`, `layout_nodes`), `idle` and `settle` are no wait.
//!
//! What it cannot see: a probe whose result is bound to a name and tested
//! later (`let r = app.press_now(..); if r.is_err()`); a negated test
//! (`!x.is_ok()`); the two arms of an `if`/`else` as alternatives (two Backs
//! in different arms count as consecutive); a Back sent another way
//! (`press_key("escape")`, a corner Back button); a helper that presses
//! Back for its caller (each Back is counted in the function that calls
//! `.back()`); and macros. The two approved helpers are skipped by name.

use super::stability::Scanned;
use super::*;

/// The approved helpers, whose own Back loop waits after every Back.
const APPROVED: &[&str] = &["back_until", "back_until_pressed"];

/// Input methods: one between two Backs means they are not consecutive.
const ACTIONS: &[&str] = &[
    "press",
    "press_now",
    "press_key",
    "long_press",
    "press_at",
    "long_press_at",
    "type_text",
    "submit",
    "scroll",
    "wheel",
    "drag",
    "drag_and_hold",
    "hover",
    "right_click",
    "press_remote",
    "press_remote_in",
    "press_window_close",
    "play_bar_option",
    "run_for",
    "fast_forward",
    "fast_forward_to",
    "open_guide_groups",
    "open_settings_playlists",
    "open_playlist_actions",
    "close_settings",
    "remote_phase",
    "remote_phase_timed",
    "queue_remote_phase_timed",
    "remote_tap",
    "remote_blur",
    "raw_key_tap",
    "press_beside",
    "repeat_key_binding",
    "compose",
    "paste",
    "clear",
    "set_sheet_detent",
    "drop_files",
    "drop_text",
];

fn is_back(t: &[&str], i: usize) -> bool {
    t[i..].starts_with(&[".", "back", "(", ")"])
}

/// A method call at `i` (`.` name `(`) that can probe a press.
fn is_probe_call(t: &[&str], i: usize) -> bool {
    t[i] == "."
        && t.get(i + 2) == Some(&"(")
        && t.get(i + 1)
            .is_some_and(|name| matches!(*name, "press" | "press_now") || name.ends_with("_now"))
}

/// How the probes in `cond` (an `if` or `while` condition) are tested:
/// `Some(true)` for failure (`is_err`, `let Err`), `Some(false)` for
/// success (`is_ok`, `let Ok`), `None` when no probe is tested.
fn probe_test(cond: &[&str]) -> Option<bool> {
    let let_form = match cond {
        ["let", "Err", ..] => Some(true),
        ["let", "Ok", ..] => Some(false),
        _ => None,
    };
    for i in 0..cond.len() {
        if !is_probe_call(cond, i) {
            continue;
        }
        if let_form.is_some() {
            return let_form;
        }
        let end = group_end(cond, i + 2);
        match cond.get(end + 1..end + 3) {
            Some([".", "is_err"]) => return Some(true),
            Some([".", "is_ok"]) => return Some(false),
            _ => {}
        }
    }
    None
}

/// The index of the `{` opening the block after a condition starting at
/// `from` (the first `{` outside brackets).
fn block_open(t: &[&str], from: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, &tok) in t.iter().enumerate().skip(from) {
        match tok {
            "(" | "[" => depth += 1,
            ")" | "]" => depth = depth.saturating_sub(1),
            "{" if depth == 0 => return Some(i),
            ";" if depth == 0 => return None,
            _ => {}
        }
    }
    None
}

/// For an `if` at `i`: its condition, its block, and its `else` part (a
/// block, or a whole `else if` chain), as token spans.
type Span = (usize, usize);
fn if_parts(t: &[&str], i: usize) -> Option<(Span, Span, Option<Span>)> {
    let open = block_open(t, i + 1)?;
    let close = group_end(t, open);
    let mut otherwise = None;
    if t.get(close + 1) == Some(&"else") {
        let start = close + 2;
        let end = match t.get(start) {
            Some(&"{") => group_end(t, start),
            Some(&"if") => if_parts(t, start)
                .map_or(start, |(_, then, rest)| rest.map_or(then.1, |rest| rest.1)),
            _ => start,
        };
        otherwise = Some((start, end + 1));
    }
    Some(((i + 1, open), (open, close + 1), otherwise))
}

fn has_back(t: &[&str], (from, to): Span) -> bool {
    (from..to.min(t.len())).any(|i| is_back(t, i))
}

fn leaves(t: &[&str], (from, to): Span) -> bool {
    t[from..to.min(t.len())]
        .iter()
        .any(|&tok| tok == "break" || tok == "return")
}

/// The loops in `span`: each loop's body span (braces included).
fn loops(t: &[&str], (from, to): Span) -> Vec<(usize, Span)> {
    let mut found = Vec::new();
    for i in from..to {
        let open = match t[i] {
            "loop" if t.get(i + 1) == Some(&"{") => Some(i + 1),
            "for" | "while" if i == 0 || t[i - 1] != "." => block_open(t, i + 1),
            _ => None,
        };
        if let Some(open) = open.filter(|&open| open < to) {
            found.push((i, (open, group_end(t, open) + 1)));
        }
    }
    found
}

/// The file being read: its tokens and its `fn` bodies by name.
struct Ctx<'t, 'a> {
    t: &'t [&'a str],
    fns: BTreeMap<&'a str, Span>,
}

impl Ctx<'_, '_> {
    /// Whether the call at `i` waits or acts, so the Backs around it are
    /// not consecutive. `deep` follows a same-file helper one level.
    fn resets(&self, i: usize, deep: bool) -> bool {
        let t = self.t;
        let name = t[i];
        if t.get(i + 1) != Some(&"(") || !name.chars().next().is_some_and(is_word) {
            return false;
        }
        if i > 0 && matches!(t[i - 1], "fn" | "!") {
            return false;
        }
        if name.starts_with("wait")
            || name.starts_with("run_until")
            || name.starts_with("back_until")
        {
            return true;
        }
        if i > 0 && t[i - 1] == "." {
            return ACTIONS.contains(&name);
        }
        // A free or path call: only one handed the app can act.
        let end = group_end(t, i + 1);
        // Handed as a value (`f(app)`, `f(&mut self.app, …)`), not used as
        // a receiver inside the arguments (`step(app.back())`).
        let handed_app =
            (i + 2..end).any(|k| matches!(t[k], "app" | "self") && matches!(t[k + 1], ")" | ","));
        if !handed_app {
            return false;
        }
        match self.fns.get(name) {
            Some(&body) if deep => (body.0..body.1).any(|k| self.resets(k, false)),
            Some(_) => true,
            None => true,
        }
    }

    /// Whether Backs at the ends of `from..to` are consecutive: nothing in
    /// between resets.
    fn quiet(&self, from: usize, to: usize) -> bool {
        !(from..to).any(|i| self.resets(i, true))
    }
}

/// The sites in one `fn` body, counted by shape. A site is known by the
/// token it starts at (the `if`, the `Err` arm, the `while`, a back-back's
/// first Back), so one seen from a nested loop and from the whole body
/// counts once.
fn shapes(cx: &Ctx<'_, '_>, body: Span) -> BTreeMap<&'static str, usize> {
    let t = cx.t;
    let mut found: BTreeSet<(&'static str, usize)> = BTreeSet::new();
    for i in body.0..body.1 {
        if t[i] == "if"
            && let Some((cond, then, otherwise)) = if_parts(t, i)
        {
            match probe_test(&t[cond.0..cond.1]) {
                Some(true) if has_back(t, then) => {
                    found.insert(("probe-branch", i));
                }
                Some(false) if otherwise.is_some_and(|span| has_back(t, span)) => {
                    found.insert(("probe-branch", i));
                }
                _ => {}
            }
        }
        if t[i] == "match"
            && let Some(open) = block_open(t, i + 1)
            && (i + 1..open).any(|k| is_probe_call(t, k))
        {
            let close = group_end(t, open);
            let mut k = open + 1;
            while k < close {
                if t[k] == "Err" && matches!(t[k - 1], "{" | "," | "}") {
                    let arrow = (k..close).find(|&a| t[a..].starts_with(&["=", ">"]));
                    if let Some(arrow) = arrow {
                        let end = if t.get(arrow + 2) == Some(&"{") {
                            group_end(t, arrow + 2) + 1
                        } else {
                            (arrow..close)
                                .find(|&e| t[e] == "," && quiet_depth(t, arrow, e))
                                .unwrap_or(close)
                        };
                        if has_back(t, (arrow, end)) {
                            found.insert(("probe-branch", k));
                        }
                        k = end;
                        continue;
                    }
                }
                k += 1;
            }
        }
    }
    for (start, body_span) in loops(t, body) {
        if !has_back(t, body_span) {
            continue;
        }
        if t[start] == "while" && probe_test(&t[start + 1..body_span.0]) == Some(true) {
            found.insert(("probe-loop", start));
        }
        for i in body_span.0..body_span.1 {
            if t[i] == "if"
                && let Some((cond, then, _)) = if_parts(t, i)
                && probe_test(&t[cond.0..cond.1]) == Some(false)
                && leaves(t, then)
            {
                found.insert(("probe-loop", i));
            }
        }
        let backs: Vec<_> = (body_span.0..body_span.1)
            .filter(|&i| is_back(t, i))
            .collect();
        let (first, last) = (backs[0], backs[backs.len() - 1]);
        if cx.quiet(last + 4, body_span.1) && cx.quiet(body_span.0, first) {
            found.insert(("back-back", first));
        }
    }
    let backs: Vec<_> = (body.0..body.1).filter(|&i| is_back(t, i)).collect();
    for pair in backs.windows(2) {
        if cx.quiet(pair[0] + 4, pair[1]) {
            found.insert(("back-back", pair[0]));
        }
    }
    let mut counts = BTreeMap::new();
    for (shape, _) in found {
        *counts.entry(shape).or_default() += 1;
    }
    counts
}

/// Whether `from..to` closes every bracket it opens (a `,` there ends a
/// match arm).
fn quiet_depth(t: &[&str], from: usize, to: usize) -> bool {
    let mut depth = 0isize;
    for &tok in &t[from..to] {
        match tok {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth -= 1,
            _ => {}
        }
    }
    depth == 0
}

/// How many sites of each shape every `<file>::<fn>` in `file` has.
fn sites(file: &Scanned<'_>) -> BTreeMap<(String, &'static str), usize> {
    let mut found = BTreeMap::new();
    let cx = Ctx {
        t: &file.tokens,
        fns: file.fns.iter().map(|item| (item.name, item.body)).collect(),
    };
    for item in &file.fns {
        if APPROVED.contains(&item.name) {
            continue;
        }
        for (shape, n) in shapes(&cx, item.body) {
            found.insert((format!("{}::{}", file.name, item.name), shape), n);
        }
    }
    found
}

fn scenario_sites() -> BTreeMap<(String, &'static str), usize> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/app");
    let mut paths = Vec::new();
    sources(&root, &mut paths);
    let mut found = BTreeMap::new();
    for path in paths {
        let name = file_name(&root, &path);
        if name == "architecture.rs" || name.starts_with("architecture/") {
            continue;
        }
        let source = std::fs::read_to_string(path).unwrap();
        found.extend(sites(&Scanned::new(name, &source)));
    }
    found
}

#[test]
fn probe_and_back_helpers_only_shrink() {
    let found: BTreeMap<String, usize> = scenario_sites()
        .into_iter()
        .map(|((key, shape), n)| (format!("{key} {shape}"), n))
        .collect();
    let expected: BTreeMap<String, usize> = PRESS_PROBES
        .iter()
        .map(|&(key, n)| (key.to_owned(), n))
        .collect();
    if bless_counts("press-probes", &expected, &found, true) {
        return;
    }
    let added: Vec<_> = found
        .iter()
        .filter(|&(key, n)| *n > expected.get(key).copied().unwrap_or_default())
        .map(|(key, n)| format!("{key}\t{n}"))
        .collect();
    assert!(
        added.is_empty(),
        "Back without waiting for the screen to answer the last Back \
         (docs/test-stability.md category 4):\n{}\n\
         Use AppHeadlessExt::back_until_pressed(selector, max_backs) to press a target \
         the screen may hide, or back_until(what, max_backs, done) to Back to a state; \
         between two Backs, wait for what the first one changes.",
        added.join("\n")
    );
    let stale: Vec<_> = expected
        .iter()
        .filter(|&(key, n)| found.get(key) != Some(n))
        .map(|(key, n)| format!("{key}\t{n}"))
        .collect();
    assert!(
        stale.is_empty(),
        "Shrink press-probes.tsv with IPTV_ARCHITECTURE_BLESS=1: {stale:?}"
    );
}

#[cfg(test)]
fn shapes_of(source: &str) -> BTreeMap<(String, &'static str), usize> {
    sites(&Scanned::new("x.rs".to_owned(), source))
}

#[test]
fn the_detector_flags_each_shape() {
    let cases = [
        (
            "fn open(app: &mut Headless) { if app.press_now(ITEM).is_err() { step(app.back()); step(app.press(ITEM)); } }",
            "probe-branch",
        ),
        (
            "fn open(app: &mut Headless) { if app.screen().matches(X).unwrap() && app.press_now(X).is_ok() { done(); } else { step(app.back()); } }",
            "probe-branch",
        ),
        (
            "fn open(app: &mut Headless) { if let Err(e) = app.press_now(X) { let _ = e; step(app.back()); } }",
            "probe-branch",
        ),
        (
            "fn open(app: &mut Headless) { match app.press_now(X) { Ok(()) => {} Err(_) => { step(app.back()); } } }",
            "probe-branch",
        ),
        (
            "fn leave(app: &mut Headless) { for _ in 0..3 { if app.press_now(TAB).is_ok() { break; } step(app.back()); } }",
            "probe-loop",
        ),
        (
            "fn open(app: &mut Headless) { for _ in 0..5 { if app.press(ITEM).is_ok() { return; } step(app.back()); } }",
            "probe-loop",
        ),
        (
            "fn open(app: &mut Headless) { while app.press_now(ITEM).is_err() { step(app.back()); } }",
            "probe-loop",
        ),
        (
            "fn twice(app: &mut Headless) { step(app.back()); step(app.back()); }",
            "back-back",
        ),
        (
            "fn full(app: &Headless) -> bool { app.screen().matches(V).unwrap() } fn out(app: &mut Headless) { for _ in 0..3 { if !full(app) { break; } step(app.back()); } }",
            "back-back",
        ),
        (
            "fn guide(app: &mut Headless) { for _ in 0..4 { if preview(app.screen()) { return; } step(app.back()); } }",
            "back-back",
        ),
    ];
    for (source, shape) in cases {
        assert!(
            shapes_of(source).contains_key(&("x.rs::".to_owned() + fn_name(source), shape)),
            "{shape} not found in {source}: {:?}",
            shapes_of(source)
        );
    }
}

#[cfg(test)]
fn fn_name(source: &str) -> &str {
    let rest = source.rsplit_once("fn ").unwrap().1;
    &rest[..rest.find('(').unwrap()]
}

#[test]
fn the_detector_passes_waits_actions_and_the_approved_helpers() {
    for source in [
        // The approved helpers.
        "fn open(app: &mut Headless) { step(app.back_until_pressed(ITEM, 5)); }",
        "fn back_until_pressed(&mut self, s: &str, n: usize) -> R { loop { if self.press_now(s).is_ok() { return Ok(()); } self.back()?; } }",
        // A wait or an action between two Backs.
        "fn two(app: &mut Headless) { step(app.back()); step(app.wait_for_gone(MENU, WAIT)); step(app.back()); }",
        "fn two(app: &mut Headless) { step(app.back()); step(app.press_key(\"down\")); step(app.back()); }",
        "fn two(app: &mut Headless) { step(app.back()); crate::menus::close_menu(app); step(app.back()); }",
        "fn guide(app: &mut Headless) { for _ in 0..4 { step(app.back()); step(app.wait_for(X)); } }",
        "fn close_menu(app: &mut Headless) { step(app.wait_for_gone(MENU, WAIT)); } fn two(app: &mut Headless) { step(app.back()); close_menu(app); step(app.back()); }",
        // A probe that only branches, with a real wait after it.
        "fn open(app: &mut Headless) { if app.press_now(X).is_err() { step(app.wait_for(Y)); } }",
        "fn find(app: &mut Headless) { for _ in 0..15 { if app.press_now(X).is_ok() { break; } step(app.press_key(\"down\")); } }",
        // A negative assertion and a reported failure.
        "fn neg(app: &mut Headless) { assert!(app.press_now(X).is_err()); step(app.back()); }",
        "fn report(app: &mut Headless) { if let Err(e) = app.press(X) { panic!(\"{e}\"); } }",
    ] {
        assert!(
            shapes_of(source).is_empty(),
            "{source}: {:?}",
            shapes_of(source)
        );
    }
}
