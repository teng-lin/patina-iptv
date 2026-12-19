//! The shrink-only stability ratchet for the test code of the other crates
//! (`docs/test-stability.md`, "Non-app tests"). The scenario ratchet in
//! `stability.rs` covers `tests/app`; this covers the unit and integration
//! tests of the crates with real timers, sockets or OS resources. Its rules
//! are the survey's: a time bound is either exact on a paused clock or
//! scaled (`iptv_net::testing`), and a freed port is never expected to stay
//! free.
//!
//! Keys are `<file relative to crates/>::<fn> <rule>`, counted in
//! `architecture-data/test-stability-crates.tsv`. A count may fall, never
//! rise, and a new key may not appear.

use super::stability::Scanned;
use super::*;

/// The crates whose test code is scanned (the whole of `src` and `tests`).
const CRATES: &[&str] = &[
    "iptv-cast",
    "iptv-epg",
    "iptv-import",
    "iptv-net",
    "iptv-player-mpv",
    "iptv-runtime",
    "iptv-store-sqlite",
    "iptv-sync",
    "iptv-tui",
    "iptv-tunnel",
];

/// The application's own unit tests (`src`) and its other integration tests
/// (`tests/*.rs`). Its scenario harness (`tests/app`) has its own ratchet.
const APP_ROOTS: &[&str] = &["iptv-app/src", "iptv-app/tests"];
const APP_SCENARIOS: &str = "iptv-app/tests/app/";

/// Whether a path component names test code: `tests`, `foo_tests`,
/// `test_foo`, and the app's fake directories.
fn is_test_component(component: &str) -> bool {
    let stem = component.strip_suffix(".rs").unwrap_or(component);
    matches!(stem, "test" | "tests" | "fakes" | "test_support")
        || stem.ends_with("_tests")
        || stem.ends_with("_test")
        || stem.starts_with("test_")
}

/// Whether the whole file is test code.
fn is_test_file(relative: &str) -> bool {
    let mut parts = relative.split('/');
    let _crate = parts.next();
    parts.any(is_test_component)
}

/// Whether a `cfg` predicate holds only in test builds: `test`, an `all(…)`
/// with a test-only argument, or an `any(…)` whose every argument is
/// test-only. `any(target_os = "android", test)` also compiles on Android and
/// `not(test)` never compiles under test, so neither is test-only.
fn test_only(predicate: &[&str]) -> bool {
    match predicate {
        ["test"] => true,
        [name @ ("all" | "any"), "(", .., ")"] => {
            let arguments = call_arguments(predicate, 1);
            let holds = |&(from, to): &(usize, usize)| test_only(&predicate[from..to]);
            if *name == "all" {
                arguments.iter().any(holds)
            } else {
                !arguments.is_empty() && arguments.iter().all(holds)
            }
        }
        _ => false,
    }
}

/// The test-only modules of a source file: the token span of each inline
/// block (`mod x { … }`, braces excluded), and the names of the out-of-line
/// declarations (`mod x;`), whose files are test files of their own.
fn test_modules<'a>(tokens: &[&'a str]) -> (Vec<(usize, usize)>, Vec<&'a str>) {
    let (mut inline, mut declared) = (Vec::new(), Vec::new());
    for i in 0..tokens.len() {
        if !tokens[i..].starts_with(&["#", "[", "cfg", "("]) {
            continue;
        }
        let predicate_end = group_end(tokens, i + 3);
        if !test_only(&tokens[i + 4..predicate_end.min(tokens.len())]) {
            continue;
        }
        // Further attributes, a visibility, then the item.
        let mut next = group_end(tokens, i + 1) + 1;
        while tokens.get(next) == Some(&"#") && tokens.get(next + 1) == Some(&"[") {
            next = group_end(tokens, next + 1) + 1;
        }
        if tokens.get(next) == Some(&"pub") {
            next += 1;
            if tokens.get(next) == Some(&"(") {
                next = group_end(tokens, next) + 1;
            }
        }
        if tokens.get(next) != Some(&"mod") {
            continue;
        }
        let (Some(name), Some(open)) = (tokens.get(next + 1), tokens.get(next + 2)) else {
            continue;
        };
        match *open {
            "{" => inline.push((next + 3, group_end(tokens, next + 2))),
            ";" => declared.push(*name),
            _ => {}
        }
    }
    (inline, declared)
}

/// The files that `#[cfg(test)] mod <name>;` declarations in `relative`
/// name: `<dir>/<name>.rs` and `<dir>/<name>/mod.rs`, where `<dir>` is the
/// file's own directory for `mod.rs`, `lib.rs` and `main.rs`, and the
/// directory named like the file otherwise. The module's descendants live
/// under `<dir>/<name>/`.
fn declared_test_files(relative: &str, names: &[&str]) -> Vec<String> {
    let base = match relative.rsplit_once('/') {
        Some((dir, "mod.rs" | "lib.rs" | "main.rs")) => dir.to_owned(),
        _ => relative.strip_suffix(".rs").unwrap_or(relative).to_owned(),
    };
    names
        .iter()
        .flat_map(|name| [format!("{base}/{name}.rs"), format!("{base}/{name}/")])
        .collect()
}

/// Whether the file imports `sleep` from `std::thread`, so that a bare
/// `sleep(` there is the real one, even on a paused clock.
fn imports_std_sleep(tokens: &[&str]) -> bool {
    tokens.iter().enumerate().any(|(i, token)| {
        *token == "use" && (i == 0 || !matches!(tokens[i - 1], "." | "::")) && {
            let end = tokens[i..]
                .iter()
                .position(|t| *t == ";")
                .map_or(tokens.len(), |n| i + n);
            let statement = &tokens[i..end];
            ["std", "thread", "sleep"]
                .iter()
                .all(|name| statement.contains(name))
        }
    })
}

/// Whether the function whose body starts at `body_start` runs on a paused
/// clock: `start_paused` among its attributes, or a `time::pause()` call in
/// its body. Time there is virtual, so a sleep or a deadline is exact.
fn paused(file: &Scanned<'_>, function: &FnItem<'_>) -> bool {
    let tokens = &file.tokens;
    let (start, end) = function.body;
    let named = (0..start)
        .rev()
        .find(|&k| tokens[k] == "fn" && tokens.get(k + 1) == Some(&function.name));
    let attributes = named.is_some_and(|k| {
        tokens[..k]
            .iter()
            .rev()
            .take_while(|token| !matches!(**token, "}" | ";" | "{"))
            .any(|token| *token == "start_paused")
    });
    attributes
        || (start..end).any(|i| {
            tokens[i] == "pause"
                && i > 0
                && tokens[i - 1] == "::"
                && tokens.get(i + 1) == Some(&"(")
        })
}

/// Helpers that put real sockets under a paused clock without naming a
/// socket type in the test: the scan cannot follow calls, so these are named.
/// (A paused test calling any other helper that does real I/O is invisible
/// to the scan; the guide says so.)
const REAL_IO_HELPERS: &[&str] = &["pace_socket_clock"];

/// What the scan counts in the test code of `file`, inside the token spans
/// `regions`: `"<file>::<fn> <rule>"` to a count.
///
/// The paused-clock exemption looks at the test function itself. It does not
/// follow calls: a paused test whose helper does real I/O is only caught by a
/// socket type or a name in [`REAL_IO_HELPERS`] in its own body.
fn crate_stability_counts(
    file: &Scanned<'_>,
    regions: &[(usize, usize)],
) -> BTreeMap<String, usize> {
    let tokens = &file.tokens;
    let in_region = |at: usize| regions.iter().any(|&(from, to)| from <= at && at < to);
    let std_sleep = imports_std_sleep(tokens);
    let mut counts = BTreeMap::new();
    let mut count = |at: usize, rule: &str| {
        let name = file.enclosing(at).map_or("<module>", |item| item.name);
        *counts
            .entry(format!("{}::{name} {rule}", file.name))
            .or_default() += 1;
    };
    let on_paused_clock = |at: usize| {
        file.enclosing(at)
            .is_some_and(|function| paused(file, function))
    };
    for i in (0..tokens.len()).filter(|&i| in_region(i)) {
        let rest = &tokens[i..];
        match rest {
            // `thread::sleep` is real even on a paused clock, and so is a bare
            // `sleep(` the file imports from `std::thread`; any other bare
            // `sleep(` there is Tokio's, and virtual.
            ["sleep", "(", ..] if i == 0 || !matches!(tokens[i - 1], "." | "fn") => {
                let real =
                    std_sleep || (i >= 2 && tokens[i - 1] == "::" && tokens[i - 2] == "thread");
                if real || !on_paused_clock(i) {
                    count(i, "sleep");
                }
            }
            ["Instant", "::", "now", "(", ")", "+", duration @ ..]
                if (duration.starts_with(&["Duration", "::"])
                    || duration.starts_with(&["std", "::", "time", "::", "Duration", "::"]))
                    && !on_paused_clock(i) =>
            {
                count(i, "unscaled-deadline");
            }
            ["timeout", "(", "Duration", "::", from, ..]
                if from.starts_with("from_")
                    && (i == 0 || !matches!(tokens[i - 1], "." | "fn"))
                    && !on_paused_clock(i) =>
            {
                count(i, "unscaled-deadline");
            }
            ["assert" | "debug_assert", "!", "(", ..] => {
                let close = group_end(tokens, i + 2);
                let condition = &tokens[i + 3..close.min(tokens.len())];
                let elapsed = condition.iter().enumerate().any(|(k, token)| {
                    matches!(*token, "elapsed" | "duration_since")
                        && (k == 0 || condition[k - 1] != "::")
                });
                let bounded = condition
                    .iter()
                    .enumerate()
                    .any(|(k, token)| *token == "<" && (k == 0 || condition[k - 1] != "::"));
                if elapsed && bounded && !on_paused_clock(i) {
                    count(i, "elapsed-bound");
                }
            }
            // A blocking wait bounded by a literal real-time limit: these block
            // on std primitives, so a paused Tokio clock does not make them
            // virtual. (Z4 delta audit: they escaped the deadline rule.)
            // `park_timeout` is left out: its literal is a poll interval.
            [
                ".",
                "recv_timeout" | "wait_entered" | "flush_files" | "flush",
                "(",
                argument @ ..,
            ] if literal_duration(argument) => {
                count(i, "unscaled-wait");
            }
            [".", "notify_waiters", "(", ..] => count(i, "notify-waiters"),
            ["drop", "(", name, ")", ..] if i == 0 || tokens[i - 1] != "." => {
                // A bound listener's port, read and then freed: the next
                // parallel `127.0.0.1:0` bind can take it.
                let held = file.binding(name, i).is_some_and(|(from, to)| {
                    let binds = tokens[from..to]
                        .windows(2)
                        .any(|pair| pair[0] == "bind" && pair[1] == "(");
                    let read = tokens[to..i].windows(4).any(|window| {
                        window[0] == *name
                            && window[1] == "."
                            && matches!(window[2], "local_addr" | "address" | "addr")
                            && window[3] == "("
                    });
                    binds && read
                });
                if held {
                    count(i, "port-rebind");
                }
            }
            _ => {}
        }
    }
    // A paused clock beside real I/O: the runtime advances virtual time while
    // the socket or the blocking pool is still working.
    for function in &file.fns {
        if in_region(function.body.0)
            && paused(file, function)
            && tokens[function.body.0..function.body.1]
                .iter()
                .any(|token| {
                    matches!(
                        *token,
                        "TcpListener" | "UdpSocket" | "TcpStream" | "spawn_blocking"
                    ) || REAL_IO_HELPERS.contains(token)
                })
        {
            count(function.body.0, "paused-real-io");
        }
    }
    counts
}

/// Whether `tokens` start with a literal `Duration::from_…` constructor, spelled
/// with or without `std::time::`. (`ZERO` and `MAX` are not bounds, so not counted.)
fn literal_duration(tokens: &[&str]) -> bool {
    let rest = tokens
        .strip_prefix(&["std", "::", "time", "::"][..])
        .unwrap_or(tokens);
    matches!(rest, ["Duration", "::", name, ..] if name.starts_with("from_"))
}

/// What one source file's test code counts: the whole file when it is a test
/// file, otherwise the blocks of its test-only inline modules.
fn scan_file(name: &str, source: &str, whole_file: bool) -> BTreeMap<String, usize> {
    let file = Scanned::new(name.to_owned(), source);
    let regions = if whole_file {
        vec![(0, file.tokens.len())]
    } else {
        test_modules(&file.tokens).0
    };
    crate_stability_counts(&file, &regions)
}

/// The test code of every crate in scope, scanned: all keys and counts.
fn scan_crates(crates: &Path) -> BTreeMap<String, usize> {
    let mut roots: Vec<PathBuf> = CRATES
        .iter()
        .flat_map(|name| {
            [
                crates.join(name).join("src"),
                crates.join(name).join("tests"),
            ]
        })
        .collect();
    roots.extend(APP_ROOTS.iter().map(|root| crates.join(root)));
    let mut sources_by_name = BTreeMap::new();
    for root in roots.into_iter().filter(|root| root.is_dir()) {
        let mut paths = Vec::new();
        sources(&root, &mut paths);
        for path in paths {
            let name = file_name(crates, &path);
            if !name.starts_with(APP_SCENARIOS) {
                sources_by_name.insert(name, std::fs::read_to_string(&path).unwrap());
            }
        }
    }
    // Files and directories that `#[cfg(test)] mod x;` declarations name.
    let declared: BTreeSet<String> = sources_by_name
        .iter()
        .flat_map(|(name, source)| {
            let tokens = rust_tokens(source);
            declared_test_files(name, &test_modules(&tokens).1)
        })
        .collect();
    let declared_test_file = |name: &str| {
        declared.iter().any(|entry| {
            name == entry || (entry.ends_with('/') && name.starts_with(entry.as_str()))
        })
    };
    let mut counts = BTreeMap::new();
    for (name, source) in &sources_by_name {
        let whole_file = is_test_file(name) || declared_test_file(name);
        counts.extend(scan_file(name, source, whole_file));
    }
    counts
}

#[test]
fn crate_test_stability_exceptions_only_shrink() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let actual = scan_crates(&crates);
    let expected = TEST_STABILITY_CRATES
        .iter()
        .map(|&(key, n)| (key.to_owned(), n))
        .collect();
    if bless_counts("test-stability-crates", &expected, &actual, true) {
        return;
    }
    let mut changes = Vec::new();
    for (key, n) in &actual {
        if *n > expected.get(key).copied().unwrap_or_default() {
            changes.push(format!("{key}\t{n}"));
        }
    }
    assert!(
        changes.is_empty(),
        "New stability exceptions in the crates' test code (docs/test-stability.md, \
         \"Non-app tests\"):\n{}\n\
         Pause the clock and keep the bound exact, or scale it with \
         iptv_net::testing::{{scaled_duration, eventually}}; hold a \
         refused_endpoint instead of freeing a port; wait on a latch, not a sleep.",
        changes.join("\n")
    );
    let stale: Vec<_> = expected
        .iter()
        .filter(|(key, n)| actual.get(*key) != Some(n))
        .collect();
    assert!(
        stale.is_empty(),
        "Shrink test-stability-crates.tsv with IPTV_ARCHITECTURE_BLESS=1: {stale:?}"
    );
}

fn counts_of(source: &str, file: &str) -> Vec<(String, usize)> {
    scan_file(file, source, false).into_iter().collect()
}

fn keyed(rows: &[(&str, usize)]) -> Vec<(String, usize)> {
    rows.iter().map(|&(key, n)| (key.to_owned(), n)).collect()
}

#[test]
fn sleep_fires_on_real_sleeps_and_skips_a_paused_clocks_virtual_one() {
    let source = r#"
        #[cfg(test)]
        mod tests {
            #[test]
            fn real() {
                std::thread::sleep(d);
                thread::sleep(d);
                sleep(d);
                tokio::time::sleep(d).await;
            }
            #[tokio::test(start_paused = true)]
            async fn paused_virtual() { tokio::time::sleep(d).await; sleep(d).await; }
            #[tokio::test]
            async fn pauses_in_the_body() {
                tokio::time::pause();
                sleep(d).await;
                std::thread::sleep(d);
            }
            #[test]
            fn safe() { clock.sleep(d); let sleeper = 1; eventually("x", d, || ok()); }
        }
    "#;
    assert_eq!(
        counts_of(source, "c/src/x.rs"),
        keyed(&[
            ("c/src/x.rs::pauses_in_the_body sleep", 1),
            ("c/src/x.rs::real sleep", 4),
        ])
    );
}

#[test]
fn unscaled_deadline_fires_on_a_real_deadline_and_skips_scaled_and_paused_ones() {
    let source = r#"
        #[cfg(test)]
        mod tests {
            fn real() {
                let end = Instant::now() + Duration::from_secs(2);
                let end = std::time::Instant::now() + std::time::Duration::from_secs(2);
                tokio::time::timeout(Duration::from_millis(50), rx).await;
                timeout(Duration::from_secs(1), rx).await;
            }
            fn scaled() {
                let end = Instant::now() + scaled_duration(Duration::from_secs(2));
                timeout(scaled_duration(d), rx).await;
                timeout(budget, rx).await;
                helper.timeout(Duration::from_secs(1));
            }
            #[tokio::test(start_paused = true)]
            async fn paused() {
                let end = Instant::now() + Duration::from_secs(2);
                timeout(Duration::from_secs(1), rx).await;
            }
        }
    "#;
    assert_eq!(
        counts_of(source, "c/src/x.rs"),
        keyed(&[("c/src/x.rs::real unscaled-deadline", 4)])
    );
}

#[test]
fn unscaled_wait_fires_on_literal_blocking_limits_even_on_a_paused_clock() {
    let source = r#"
        #[cfg(test)]
        mod tests {
            fn real() {
                rx.recv_timeout(Duration::from_secs(5)).unwrap();
                assert!(gate.wait_entered(std::time::Duration::from_secs(5)));
                assert!(owner.flush_files(std::time::Duration::from_secs(2)));
                assert!(files.flush(Duration::from_secs(20)));
            }
            fn scaled() {
                rx.recv_timeout(scaled_duration(Duration::from_secs(5))).unwrap();
                rx.recv_timeout(limit).unwrap();
                writer.flush().unwrap();
                gate.wait_entered(WAIT);
                std::thread::park_timeout(Duration::from_millis(5));
            }
            #[tokio::test(start_paused = true)]
            async fn paused() {
                rx.recv_timeout(Duration::from_secs(5)).unwrap();
            }
        }
    "#;
    assert_eq!(
        counts_of(source, "c/src/x.rs"),
        keyed(&[
            ("c/src/x.rs::paused unscaled-wait", 1),
            ("c/src/x.rs::real unscaled-wait", 4),
        ])
    );
}

#[test]
fn elapsed_bound_fires_on_a_real_upper_bound_and_skips_exact_virtual_time() {
    let source = r#"
        #[cfg(test)]
        mod tests {
            fn real() {
                assert!(start.elapsed() < Duration::from_secs(3));
                assert!(start.elapsed() <= Duration::from_secs(3), "slow");
                assert!(later.duration_since(earlier) < limit);
                let elapsed = start.elapsed();
                assert!(elapsed < Duration::from_secs(1));
            }
            fn safe() {
                assert_eq!(start.elapsed(), Duration::from_secs(5));
                assert_eq!(elapsed, Duration::from_secs(5));
                assert!(start.elapsed() >= Duration::from_secs(5));
                assert!(elapsed >= Duration::from_secs(5));
                assert!(count < 3);
                let parsed = text.parse::<u8>();
            }
            #[tokio::test(start_paused = true)]
            async fn paused() { assert!(start.elapsed() < Duration::from_secs(3)); }
        }
    "#;
    assert_eq!(
        counts_of(source, "c/src/x.rs"),
        keyed(&[("c/src/x.rs::real elapsed-bound", 4)])
    );
}

#[test]
fn paused_real_io_fires_when_a_paused_test_names_a_socket_or_the_blocking_pool() {
    let source = r#"
        #[cfg(test)]
        mod tests {
            #[tokio::test(start_paused = true)]
            async fn paused_socket() { let l = TcpListener::bind(a).await; }
            #[tokio::test]
            async fn paused_inside() {
                tokio::time::pause();
                tokio::task::spawn_blocking(|| 1).await;
            }
            #[tokio::test(start_paused = true)]
            async fn paused_in_memory() { let (a, b) = tokio::io::duplex(8); }
            #[tokio::test]
            async fn real_socket() { let s = TcpStream::connect(a).await; }
            fn pauses_a_player() { player.pause(); let s = UdpSocket::bind(a); }
        }
    "#;
    assert_eq!(
        counts_of(source, "c/src/x.rs"),
        keyed(&[
            ("c/src/x.rs::paused_inside paused-real-io", 1),
            ("c/src/x.rs::paused_socket paused-real-io", 1),
        ])
    );
}

#[test]
fn port_rebind_fires_on_a_bound_port_read_then_freed_and_skips_a_held_endpoint() {
    let source = r#"
        #[cfg(test)]
        mod tests {
            async fn std_listener() {
                let listener = TcpListener::bind(any).unwrap();
                let endpoint = format!("http://{}", listener.local_addr().unwrap());
                drop(listener);
            }
            async fn helper_bind() {
                let dead = Accessory::bind().await;
                let address = dead.address();
                drop(dead);
            }
            async fn held() {
                let refused = refused_endpoint();
                let endpoint = refused.local_addr().unwrap();
                drop(refused);
            }
            async fn dropped_unread() {
                let listener = TcpListener::bind(any).unwrap();
                drop(listener);
            }
            async fn kept() {
                let listener = TcpListener::bind(any).unwrap();
                let address = listener.local_addr().unwrap();
                serve(listener, address);
            }
            async fn other_binding() {
                let a = TcpListener::bind(any).unwrap();
                let address = a.local_addr().unwrap();
                let b = make();
                drop(b);
            }
        }
    "#;
    assert_eq!(
        counts_of(source, "c/src/x.rs"),
        keyed(&[
            ("c/src/x.rs::helper_bind port-rebind", 1),
            ("c/src/x.rs::std_listener port-rebind", 1),
        ])
    );
}

#[test]
fn notify_waiters_fires_and_notify_one_is_safe() {
    let source = r#"
        #[cfg(test)]
        mod tests {
            fn lost_wakeup() { latch.notify_waiters(); }
            fn stored_permit() { latch.notify_one(); let waiters = 1; }
        }
    "#;
    assert_eq!(
        counts_of(source, "c/src/x.rs"),
        keyed(&[("c/src/x.rs::lost_wakeup notify-waiters", 1)])
    );
}

#[test]
fn only_test_code_is_scanned() {
    let production = r#"
        fn shipped() { std::thread::sleep(d); latch.notify_waiters(); }
        #[cfg(test)]
        fn helper_before_the_module() {}
        fn shipped_again() { thread::sleep(d); }
        #[cfg(not(test))]
        mod real_only { fn a() { thread::sleep(d); } }
        #[cfg(all(test, feature = "x"))]
        #[allow(dead_code)]
        pub(crate) mod tests {
            fn case() { thread::sleep(d); }
        }
    "#;
    assert_eq!(
        counts_of(production, "c/src/x.rs"),
        keyed(&[("c/src/x.rs::case sleep", 1)])
    );
    let no_module = "fn shipped() { std::thread::sleep(d); }";
    assert_eq!(counts_of(no_module, "c/src/x.rs"), keyed(&[]));
    assert!(is_test_file("iptv-net/src/live/tests.rs"));
    assert!(is_test_file("iptv-net/src/live/soak_tests.rs"));
    assert!(is_test_file("iptv-net/src/test_transport.rs"));
    assert!(is_test_file("iptv-net/tests/it/net.rs"));
    assert!(is_test_file("iptv-app/src/stores/fakes/window_tests.rs"));
    assert!(is_test_file("iptv-cast/src/airplay/hap/tests.rs"));
    assert!(!is_test_file("iptv-net/src/live.rs"));
    assert!(!is_test_file("iptv-runtime/src/testing.rs"));
    assert!(!is_test_file("iptv-runtime/src/latest.rs"));
}

#[test]
fn code_after_an_inline_test_module_is_not_scanned() {
    let source = r#"
        fn before() { thread::sleep(d); }
        #[cfg(test)]
        mod tests {
            fn inside() { thread::sleep(d); }
            mod nested { fn deeper() { thread::sleep(d); } }
        }
        fn shipped_after() { thread::sleep(d); latch.notify_waiters(); }
        impl Shipped { fn also_after(&self) { thread::sleep(d); } }
        #[cfg(test)]
        mod more_tests { fn second() { thread::sleep(d); } }
    "#;
    assert_eq!(
        counts_of(source, "c/src/x.rs"),
        keyed(&[
            ("c/src/x.rs::deeper sleep", 1),
            ("c/src/x.rs::inside sleep", 1),
            ("c/src/x.rs::second sleep", 1),
        ])
    );
}

#[test]
fn an_out_of_line_test_module_declaration_starts_no_region() {
    let source = r#"
        #[cfg(test)]
        mod x_tests;
        #[cfg(test)]
        pub(crate) mod fixtures;
        fn shipped() { thread::sleep(d); }
    "#;
    assert_eq!(counts_of(source, "c/src/x.rs"), keyed(&[]));
}

#[test]
fn an_out_of_line_test_module_makes_its_own_file_a_test_file() {
    let tokens = rust_tokens("#[cfg(test)] mod x_tests; #[cfg(test)] pub(crate) mod fixtures;");
    let (inline, declared) = test_modules(&tokens);
    assert!(inline.is_empty());
    assert_eq!(declared, ["x_tests", "fixtures"]);
    // `mod.rs`, `lib.rs` and `main.rs` declare into their own directory; any
    // other file into the directory named like it.
    assert_eq!(
        declared_test_files("c/src/live.rs", &declared),
        [
            "c/src/live/x_tests.rs",
            "c/src/live/x_tests/",
            "c/src/live/fixtures.rs",
            "c/src/live/fixtures/"
        ]
    );
    assert_eq!(
        declared_test_files("c/src/live/mod.rs", &["fixtures"]),
        ["c/src/live/fixtures.rs", "c/src/live/fixtures/"]
    );
    assert_eq!(
        declared_test_files("c/src/lib.rs", &["fixtures"]),
        ["c/src/fixtures.rs", "c/src/fixtures/"]
    );
    // The declared file is scanned whole, and the declaring file is not.
    let fixture = "fn helper() { thread::sleep(d); }";
    assert_eq!(
        scan_file("c/src/live/fixtures.rs", fixture, true)
            .into_iter()
            .collect::<Vec<_>>(),
        keyed(&[("c/src/live/fixtures.rs::helper sleep", 1)])
    );
    assert_eq!(
        scan_file(
            "c/src/live.rs",
            "#[cfg(test)] mod fixtures; fn shipped() { thread::sleep(d); }",
            false
        )
        .into_iter()
        .collect::<Vec<_>>(),
        keyed(&[])
    );
}

#[test]
fn a_gate_that_also_compiles_outside_tests_is_not_a_test_region() {
    let source = r#"
        #[cfg(any(target_os = "android", test))]
        mod helpers { fn shipped_on_android() { thread::sleep(d); } }
        #[cfg(any(test, feature = "fixtures"))]
        mod fixtures { fn shipped_with_fixtures() { thread::sleep(d); } }
        #[cfg(not(test))]
        mod real { fn production() { thread::sleep(d); } }
        #[cfg(feature = "x")]
        #[cfg(test)]
        mod stacked { fn tested() { thread::sleep(d); } }
        #[cfg(all(test, feature = "x"))]
        mod both { fn narrowed() { thread::sleep(d); } }
    "#;
    assert_eq!(
        counts_of(source, "c/src/x.rs"),
        keyed(&[
            ("c/src/x.rs::narrowed sleep", 1),
            ("c/src/x.rs::tested sleep", 1),
        ])
    );
}

#[test]
fn a_test_module_gated_off_wasm_is_scanned() {
    let source = r#"
        #[cfg(all(test, not(target_family = "wasm")))]
        mod native_tests { fn on_native() { thread::sleep(d); } }
        #[cfg(all(not(target_family = "wasm"), test))]
        mod reversed { fn here_too() { thread::sleep(d); } }
        #[cfg(all(not(target_family = "wasm"), feature = "x"))]
        mod production { fn not_a_test() { thread::sleep(d); } }
    "#;
    assert_eq!(
        counts_of(source, "c/src/x.rs"),
        keyed(&[
            ("c/src/x.rs::here_too sleep", 1),
            ("c/src/x.rs::on_native sleep", 1),
        ])
    );
}

#[test]
fn a_sleep_imported_from_std_thread_counts_on_a_paused_clock() {
    let source = r#"
        #[cfg(test)]
        mod tests {
            use std::thread::sleep;
            #[tokio::test(start_paused = true)]
            async fn really_sleeps() { sleep(d); }
        }
        #[cfg(test)]
        mod other {
            use std::{thread::{self, sleep}, time::Duration};
            #[tokio::test(start_paused = true)]
            async fn also() { sleep(d); }
        }
    "#;
    assert_eq!(
        counts_of(source, "c/src/x.rs"),
        keyed(&[
            ("c/src/x.rs::also sleep", 1),
            ("c/src/x.rs::really_sleeps sleep", 1),
        ])
    );
    let tokio = r#"
        #[cfg(test)]
        mod tests {
            use tokio::time::{sleep, Duration};
            #[tokio::test(start_paused = true)]
            async fn virtual_sleep() { sleep(d).await; }
        }
    "#;
    assert_eq!(counts_of(tokio, "c/src/x.rs"), keyed(&[]));
}

#[test]
fn a_paused_test_pacing_real_sockets_through_the_known_helper_is_real_io() {
    let source = r#"
        #[cfg(test)]
        mod tests {
            #[tokio::test(start_paused = true)]
            async fn paced() { pace_socket_clock(); serve().await; }
            #[tokio::test(start_paused = true)]
            async fn in_memory() { serve().await; }
            #[tokio::test]
            async fn unpaused() { pace_socket_clock(); }
        }
    "#;
    assert_eq!(
        counts_of(source, "c/src/x.rs"),
        keyed(&[("c/src/x.rs::paced paused-real-io", 1)])
    );
}

/// `IPTV_TEST_WAIT_SCALE` has two readers: `iptv-test-headless` for the
/// scenarios (a crate whose own tests do not run) and `iptv_net::testing` for
/// the other crates' tests. They must agree.
#[test]
fn the_scenario_and_crate_wait_scales_read_the_variable_alike() {
    for raw in [
        None,
        Some(""),
        Some("0"),
        Some("-1"),
        Some("x"),
        Some("2"),
        Some(" 3 "),
        Some("4294967296"),
    ] {
        assert_eq!(
            iptv_test_headless::parse_wait_scale(raw),
            iptv_net::testing::parse_wait_scale(raw),
            "{raw:?}"
        );
    }
    assert_eq!(
        iptv_test_headless::wait_scale(),
        iptv_net::testing::wait_scale()
    );
    let d = std::time::Duration::from_millis(1500);
    assert_eq!(
        iptv_test_headless::scaled_duration(d),
        iptv_net::testing::scaled_duration(d)
    );
}
