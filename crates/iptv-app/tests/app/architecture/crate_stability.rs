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

/// The token where the test region of a source file starts: the first
/// `#[cfg(test)]` or `#[cfg(all(test, …))]` that gates a module. `None` when
/// there is none.
fn test_module_start(tokens: &[&str]) -> Option<usize> {
    (0..tokens.len()).find(|&i| {
        if tokens[i..].starts_with(&["#", "[", "cfg", "("]) {
            let close = group_end(tokens, i + 1);
            let gate = &tokens[i + 4..close.min(tokens.len())];
            let tests = gate.contains(&"test") && !gate.contains(&"not");
            let mut next = close + 1;
            // Further attributes, then the item: a module.
            while tokens.get(next) == Some(&"#") && tokens.get(next + 1) == Some(&"[") {
                next = group_end(tokens, next + 1) + 1;
            }
            let item = tokens.get(next).copied();
            let item = if item == Some("pub") && tokens.get(next + 1) == Some(&"(") {
                tokens.get(group_end(tokens, next + 1) + 1).copied()
            } else if item == Some("pub") {
                tokens.get(next + 1).copied()
            } else {
                item
            };
            tests && item == Some("mod")
        } else {
            false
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

/// What the scan counts in the test code of `file`, from token `region`
/// on: `"<file>::<fn> <rule>"` to a count.
fn crate_stability_counts(file: &Scanned<'_>, region: usize) -> BTreeMap<String, usize> {
    let tokens = &file.tokens;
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
    for i in region..tokens.len() {
        let rest = &tokens[i..];
        match rest {
            // `thread::sleep` is real even on a paused clock; a bare `sleep(`
            // there is Tokio's, and virtual.
            ["sleep", "(", ..] if i == 0 || !matches!(tokens[i - 1], "." | "fn") => {
                let real = i >= 2 && tokens[i - 1] == "::" && tokens[i - 2] == "thread";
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
        if function.body.0 >= region
            && paused(file, function)
            && tokens[function.body.0..function.body.1]
                .iter()
                .any(|token| {
                    matches!(
                        *token,
                        "TcpListener" | "UdpSocket" | "TcpStream" | "spawn_blocking"
                    )
                })
        {
            count(function.body.0, "paused-real-io");
        }
    }
    counts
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
    let mut counts = BTreeMap::new();
    for root in roots.into_iter().filter(|root| root.is_dir()) {
        let mut paths = Vec::new();
        sources(&root, &mut paths);
        paths.sort_unstable();
        for path in paths {
            let name = file_name(crates, &path);
            if name.starts_with(APP_SCENARIOS) {
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            let file = Scanned::new(name.clone(), &source);
            let region = if is_test_file(&name) {
                Some(0)
            } else {
                test_module_start(&file.tokens)
            };
            if let Some(region) = region {
                counts.extend(crate_stability_counts(&file, region));
            }
        }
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
    let scanned = Scanned::new(file.into(), source);
    let start = test_module_start(&scanned.tokens).unwrap_or(0);
    crate_stability_counts(&scanned, start)
        .into_iter()
        .collect()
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
    let tokens = rust_tokens(no_module);
    assert_eq!(test_module_start(&tokens), None);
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
