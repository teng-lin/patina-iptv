//! Application boundary ratchets. Each retained shell static has a specific
//! platform, cache or UI purpose. This list may shrink; domain state belongs
//! to the owned Runtime, including the workers that service its commands.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Legacy handle struct names that must not be reintroduced anywhere in `src/`.
const REMOVED_UI_STRUCTS: &[&str] = &[
    "Ui",
    "SharedUi",
    "ChromeUi",
    "CastUi",
    "GuideUi",
    "PlaybackUi",
    "ScreensUi",
];

const ALL_TREES: &[&str] = &[
    "crate",
    "guide",
    "host",
    "kit",
    "library_ui",
    "playback",
    "root",
    "screens",
    "shell",
    "stores",
    "wiring",
];

fn top_level_tree(file: &str) -> &'static str {
    if let Some((dir, _)) = file.split_once('/') {
        ALL_TREES
            .iter()
            .copied()
            .find(|&tree| tree != "crate" && tree == dir)
            .unwrap_or_else(|| {
                panic!(
                    "unregistered top-level directory `{dir}` for `{file}`; register it in ALL_TREES"
                )
            })
    } else {
        let stem = file.strip_suffix(".rs").unwrap_or(file);
        ALL_TREES
            .iter()
            .copied()
            .find(|&tree| tree != "crate" && tree == stem)
            .unwrap_or("crate")
    }
}

fn assert_tree_limits(
    actual: BTreeMap<&'static str, usize>,
    expected: &[(&'static str, usize)],
    label: &str,
) {
    assert!(
        expected.windows(2).all(|pair| pair[0].0 < pair[1].0),
        "{label} tree list must be strictly sorted by tree name"
    );
    let expected_map: BTreeMap<&'static str, usize> = expected.iter().copied().collect();
    let actual_total: usize = actual.values().sum();
    let expected_total: usize = expected_map.values().sum();
    assert_eq!(
        actual, expected_map,
        "{label} changed per tree (actual total={actual_total}, limit total={expected_total}); \
         lower only the converted tree's entry as it shrinks"
    );
}

fn struct_fields(source: &str, header: &str) -> BTreeSet<String> {
    let (_, definition) = source
        .split_once(header)
        .unwrap_or_else(|| panic!("missing `{header}`"));
    if definition.trim_start().starts_with('}') {
        return BTreeSet::new();
    }
    let (body, _) = definition
        .split_once("\n}")
        .unwrap_or_else(|| panic!("unterminated `{header}`"));
    let tokens = rust_tokens(body);
    let mut fields = BTreeSet::new();
    let mut i = 0usize;
    let mut depth = 0usize;
    while i < tokens.len() {
        if depth == 0 && tokens[i] == "#" && tokens.get(i + 1) == Some(&"[") {
            i += 2;
            let mut attr = 1usize;
            while i < tokens.len() && attr > 0 {
                match tokens[i] {
                    "[" => attr += 1,
                    "]" => attr -= 1,
                    _ => {}
                }
                i += 1;
            }
            continue;
        }
        if depth == 0 && tokens[i] == "pub" {
            i += 1;
            if tokens.get(i) == Some(&"(") {
                let mut vis = 1usize;
                i += 1;
                while i < tokens.len() && vis > 0 {
                    match tokens[i] {
                        "(" => vis += 1,
                        ")" => vis -= 1,
                        _ => {}
                    }
                    i += 1;
                }
            }
            continue;
        }
        if depth == 0
            && tokens[i].chars().next().is_some_and(is_word)
            && tokens.get(i + 1) == Some(&":")
        {
            fields.insert(tokens[i].to_owned());
            i += 2;
            // Advance past the field type to the top-level `,` separating fields.
            while i < tokens.len() {
                match tokens[i] {
                    "<" | "(" | "{" | "[" => depth += 1,
                    ">" if tokens.get(i.saturating_sub(1)) != Some(&"-") => {
                        depth = depth.saturating_sub(1);
                    }
                    ")" | "}" | "]" => depth = depth.saturating_sub(1),
                    "," if depth == 0 => {
                        i += 1;
                        break;
                    }
                    _ => {}
                }
                i += 1;
            }
            continue;
        }
        i += 1;
    }
    fields
}

#[test]
fn legacy_ui_handles_are_removed() {
    let (root, files) = app_sources();
    for file in &files {
        let name = file_name(&root, file);
        let source = code(file);
        let tokens = rust_tokens(&source);
        for pair in tokens.windows(2) {
            if pair[0] == "struct" && REMOVED_UI_STRUCTS.contains(&pair[1]) {
                panic!(
                    "{name} must not reintroduce `struct {}`; window state belongs in feature stores",
                    pair[1]
                );
            }
        }
    }
}

const SHELL_STATICS: &[(&str, &str)] = &[
    // NSH native views use these IDs and weak references to attach to a runtime-owned sender.
    ("host/native/apple_airplay/transport.rs", "NEXT_ID"),
    ("host/native/apple_airplay/transport.rs", "VIEWS"),
    // The JNI class handle and non-owning callback IDs of Android's Cast foreground service.
    ("host/native/casting/android.rs", "HOST"),
    ("host/native/casting/android.rs", "LEASES"),
    ("host/native/casting/android.rs", "NEXT_LEASE"),
    ("host/native/android_transport.rs", "RELAYS"), // JNI playback relay handles.
    ("host/backup_documents.rs", "REQUEST"),        // Android document picker signal.
    ("host/backup_documents.rs", "ANSWER"),         // Android document picker callback.
    ("wiring/capture_limits.rs", "REPORTED"),       // The host's report of what can stop a capture.
    ("host/native/keep_awake.rs", "HELD"),          // The OS idle-sleep hold while a capture runs.
    ("host/native/keep_awake.rs", "FAILED"),        // That hold failed, for the start notice.
    ("host/backup_documents.rs", "PROBE"),          // Android document picker probe request.
    ("host/backup_documents.rs", "CREATE_TEXT"), // Android non-stub text document creator probe signal.
    ("host/backup_documents.rs", "SHARE"),       // Android non-stub text share probe signal.
    ("host/backup_documents.rs", "OPEN"), // Android non-stub open-document picker probe signal.
    ("host/playlist_files/android.rs", "HOST"), // Picked playlist documents JNI class handle.
    ("stores/backup.rs", "PICKERS_FOR_TEST"), // Synthetic picker injection (headless tests).
    ("kit/content_image.rs", "CACHE"),    // Artwork cache.
    ("kit/content_image.rs", "PERMITS"),  // Artwork concurrency limit.
    ("kit/content_image.rs", "CLIENT"),   // Artwork transport cache.
    ("host/native/credential_key.rs", "TEST_KEY"), // Synthetic test key injection.
    ("host/updates/android.rs", "HOST"),  // Direct APK installer JNI class handle.
    ("host/native/external_player.rs", "HOST"), // Android chooser JNI class handle.
    ("host/native/external_player.rs", "PLAYBACK"), // External playback outlives the foreground activity.
    ("host/native/external_player.rs", "TEST_HANDLER"), // test-support-only handler probe override.
    ("host/native/credential_key/android.rs", "KEY"), // Android keystore handle.
    ("wiring/tasks.rs", "APP_OWNER"),               // UI root owner for detached local tasks.
    ("shell/desktop.rs", "WINDOW"),                 // Native window handle.
    ("playback/player_windows.rs", "FOCUSED"), // The focused player window, for the macOS app menu.
    ("playback/player_windows.rs", "WINDOWS"), // Player window handles, for a new window's size.
    ("playback/player_windows.rs", "MAIN"), // The main window's playback handle, for its multiview session.
    ("wiring/data/pages.rs", "AWAY"),       // Windows whose guide shows another time than now.
    ("shell/desktop.rs", "POINTER"),        // Pointer position within the window.
    ("shell/desktop.rs", "LAST_MOVE"),      // Pointer gesture clock.
    ("shell/desktop.rs", "TRAVELED"),       // Last pointer place, for Keys to Pointer.
    ("shell/desktop.rs", "QUITTING"),       // Stop and quit in progress (no second ask).
    ("shell/desktop.rs", "HIDDEN_BY_CLOSE"), // Closing hid the main window (#475).
    ("wiring/device.rs", "REPORTED"),       // Reactive handle of the host's device report.
    ("wiring/device.rs", "ACCESSIBILITY"),  // Reactive handle of the host's accessibility report.
    ("kit/fonts.rs", "FITTED"),             // Font measurement cache.
    ("kit/fonts.rs", "FONTS_IN"),           // Font registration flag.
    ("guide/header.rs", "ON"),              // Debug overlay environment flag cache.
    ("kit/i18n.rs", "SYSTEM"),              // System locale cache.
    ("kit/i18n.rs", "WORDING_SETTINGS"),    // cfg(test)-only scoped wording preferences.
    ("kit/i18n/pseudo.rs", "ENABLED"),      // test-support-only pseudolocale environment flag.
    ("kit/i18n/pseudo.rs", "FIXED"),        // test-support-only immutable expanded catalog.
    ("kit/input.rs", "REMOTE_PHASES"),      // test-support-only remote key phase switch.
    ("shell/input.rs", "REPEATS"),          // test-support-only keyboard repeat mirror.
    ("stores/cast.rs", "BUSY"),             // test-support-only cast handoff busy mirror.
    ("wiring/runtime_owner.rs", "RUNTIME"), // The shell's single application handle.
    ("wiring/runtime_owner.rs", "ROOT_STARTED"), // Guard: the handle is asked for on the application thread only.
    ("host.rs", "TUI_MODE"), // Host flag: TUI backend bypasses StickyCells trackball wrapper.
    ("shell/back.rs", "LEAVE"), // Host hook: Back at the top level asks first, and Yes leaves (Tizen).
    ("guide/lists.rs", "HINT_SHOWN"), // Visible navigation hint revision.
    ("host/native/platform_data.rs", "ANDROID_FILES"), // Android files directory handle.
    ("host/native/platform_data.rs", "TEST_DIRECTORY"), // Test-only explicit isolated storage handle.
    ("host/native/platform_data.rs", "HOST_STOP"), // The root owner's weak handle for off-thread host callbacks.
    ("host/web.rs", "FILES"), // Restored browser files are shared across app owners.
    ("host/web.rs", "HOST_STOP"), // The root owner's weak handle, as natively.
    ("host/native/recording_host/android.rs", "HOST"), // JNI VM/class handle for the recording host.
    ("playback/seek.rs", "PRESSES"),                   // Key gesture state.
    ("playback/seek.rs", "HOLD"),                      // Held-key gesture state.
    ("wiring/settings.rs", "REVISION"),                // Reactive settings subscription handle.
    ("playback/pip.rs", "PIP_SUPPORTED"), // The host's picture-in-picture report, for the settings offer.
    ("kit/toast.rs", "NOTICES"),          // Each window's toast signal handle.
    ("kit/toast.rs", "ACTIVE"),           // The window the viewer used last, for its toasts.
    ("host/native/simulator_entitlements.rs", "ENTITLEMENTS"), // Immutable iOS simulator plist section.
    ("kit/startup.rs", "MARKED"),                              // Startup phase instrumentation.
    ("kit/startup.rs", "FALLBACK"),                            // Startup clock instrumentation.
    ("guide/clock.rs", "SHOWN"),                               // Visible guide clock origin.
    ("playback/video.rs", "OPENS"), // Native player open instrumentation.
    ("playback/video.rs", "SOURCED"), // Native player source projection.
    // Synthetic receiver for headless Cast journeys.
    ("host/native.rs", "TEST_CAST"),
    ("host/native.rs", "TEST_NO_NETWORK_CAST"), // iPadOS without a network sender, in isolated test processes.
    ("host/native.rs", "TEST_NATIVE_CAST"), // Synthetic native sender port in isolated test processes.
    // Process-wide forwarding diagnostic logger, panic hook and rotating log handles.
    ("host/diagnostics.rs", "LOGGER"),
    ("host/native/diagnostics.rs", "ORIGIN"),
    ("host/native/diagnostics.rs", "PANIC_HOOK"),
    ("host/native/diagnostics.rs", "PANIC_DIR"),
    ("host/native/diagnostics.rs", "ACTIVATED"),
    ("host/native/diagnostics.rs", "TEMP_SEQ"),
    ("host/native/diagnostics.rs", "ENV_LOGGER"),
    ("host/native/diagnostics.rs", "IN_PANIC"),
    ("host/native/diagnostics.rs", "ANDROID_INIT"),
];

/// Platform `cfg` outside `src/host/`, the host glue: what is still to
/// move there. It may only shrink; a screen that needs a platform fact asks
/// `crate::host`.
const PLATFORM_CFG_OUTSIDE_HOST: &[&str] = &["main.rs"];

/// Whether `code` names a platform in a `cfg`.
fn platform_cfg(code: &str) -> bool {
    ["cfg(", "cfg!(", "cfg_attr("].iter().any(|start| {
        code.match_indices(start).any(|(at, _)| {
            // The condition, to its closing parenthesis (it may span lines).
            let rest = &code[at + start.len()..];
            let mut depth = 1usize;
            let end = rest
                .char_indices()
                .find(|&(_, ch)| {
                    match ch {
                        '(' => depth += 1,
                        ')' => depth -= 1,
                        _ => {}
                    }
                    depth == 0
                })
                .map_or(rest.len(), |(end, _)| end);
            let condition = &rest[..end];
            ["target_", "unix", "windows"]
                .iter()
                .any(|platform| condition.contains(platform))
        })
    })
}

fn sources(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, files);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
}

fn code(path: &Path) -> String {
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(|line| line.split("//").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Match declarations, including macro bodies and function-local statics;
/// lifetimes such as `&'static str` cannot be declarations.
fn statics(code: &str) -> Vec<&str> {
    let mut result = Vec::new();
    for (at, _) in code.match_indices("static") {
        if at > 0 {
            let before = code.as_bytes()[at - 1];
            if before == b'\'' || before.is_ascii_alphanumeric() || before == b'_' {
                continue;
            }
        }
        let rest = &code[at + "static".len()..];
        if !rest.starts_with(char::is_whitespace) {
            continue;
        }
        let rest = rest.trim_start();
        let rest = rest.strip_prefix("mut ").unwrap_or(rest).trim_start();
        let end = rest
            .find(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
            .unwrap_or(rest.len());
        // Foreign framework constants declare symbols owned by the OS;
        // only definitions with an initializer own state in this shell.
        let mut brackets = 0usize;
        let terminal = rest
            .char_indices()
            .find_map(|(at, ch)| {
                match ch {
                    '[' => brackets += 1,
                    ']' => brackets = brackets.saturating_sub(1),
                    ';' if brackets == 0 => return Some(at),
                    _ => {}
                }
                None
            })
            .unwrap_or(rest.len());
        let declaration = &rest[..terminal];
        if end != 0 && rest[end..].trim_start().starts_with(':') && declaration.contains('=') {
            result.push(&rest[..end]);
        }
    }
    result
}

fn app_sources() -> (PathBuf, Vec<PathBuf>) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&root, &mut files);
    (root, files)
}

/// The one shell file that names the store adapter: the browser host keeps
/// the store on its memory files (`Ports::store_host`), opening, persisting
/// and publishing it; every query still goes through the runtime.
const STORE_HOST: &str = "host/web/store.rs";

#[test]
fn only_runtime_can_use_the_store_adapter() {
    let (root, files) = app_sources();
    for file in files {
        let source = code(&file);
        let name = file_name(&root, &file);
        for forbidden in ["iptv_store_sqlite", "store_service::"] {
            if forbidden == "iptv_store_sqlite" && name == STORE_HOST {
                continue;
            }
            assert!(
                !source.contains(forbidden),
                "{} uses {forbidden}",
                file.display()
            );
        }
    }
}

#[test]
fn shell_statics_are_only_the_documented_platform_cache_and_ui_handles() {
    let (root, files) = app_sources();
    let mut retained = BTreeSet::new();
    for file in files {
        let name = file_name(&root, &file);
        for item in statics(&code(&file)) {
            assert!(
                SHELL_STATICS.contains(&(name.as_str(), item)),
                "{name}: {item} must belong to Runtime or an explicitly documented UI/platform handle"
            );
            assert!(
                retained.insert((name.clone(), item.to_string())),
                "{name}: duplicate static {item}"
            );
        }
    }
    for &(file, name) in SHELL_STATICS {
        assert!(
            retained.contains(&(file.to_string(), name.to_string())),
            "{file}: {name} was removed; shrink SHELL_STATICS too"
        );
    }
}

#[test]
fn platform_cfg_lives_in_the_host_modules() {
    let (root, files) = app_sources();
    let mut found = BTreeSet::new();
    for file in files {
        let name = file_name(&root, &file);
        if host_file(&name) || !platform_cfg(&code(&file)) {
            continue;
        }
        assert!(
            PLATFORM_CFG_OUTSIDE_HOST.contains(&name.as_str()),
            "{name} has a platform cfg; move it to src/host and call the host's facade"
        );
        found.insert(name);
    }
    for name in PLATFORM_CFG_OUTSIDE_HOST {
        assert!(
            found.contains(*name),
            "{name} has no platform cfg any more; shrink PLATFORM_CFG_OUTSIDE_HOST"
        );
    }
    assert!(platform_cfg("#[cfg(any(unix, test))]"));
    assert!(platform_cfg("let x = cfg!(target_os = \"ios\");"));
    assert!(platform_cfg(
        "#[cfg(all(\n    feature = \"a\",\n    windows\n))]"
    ));
    assert!(!platform_cfg(
        "#[cfg(feature = \"test-support\")] fn windows() {}"
    ));
}

#[test]
fn only_native_hosts_read_the_standard_clocks() {
    // std's clocks panic in a browser build: screens use NSH's Instant and
    // the host's wall clock (`crate::host::since_epoch`).
    let (root, files) = app_sources();
    for file in files {
        let name = file_name(&root, &file);
        if name == "host/native.rs" || name.starts_with("host/native/") {
            continue;
        }
        let code = code(&file);
        for clock in ["std::time::Instant", "SystemTime", "UNIX_EPOCH"] {
            assert!(
                !code.contains(clock),
                "{name} reads {clock}; use nsh_core::time::Instant or crate::host::since_epoch"
            );
        }
        for (at, _) in code.match_indices("std::time::{") {
            let group = &code[at..at + code[at..].find('}').unwrap_or(0)];
            assert!(!group.contains("Instant"), "{name} imports std's Instant");
        }
    }
}

#[test]
fn declarations_include_macro_and_local_statics_but_not_lifetimes() {
    assert_eq!(
        statics("thread_local! { static STATE: Cell<u32> = x; }"),
        vec!["STATE"]
    );
    assert_eq!(
        statics("fn f() { static mut local: u32 = 0; }"),
        vec!["local"]
    );
    assert_eq!(statics("pub static\n GLOBAL: usize = 0;"), vec!["GLOBAL"]);
    assert_eq!(
        statics("static KEY: OnceLock<[u8; 32]> = OnceLock::new();"),
        vec!["KEY"]
    );
    assert!(statics("unsafe extern \"C\" { static HOST_NAME: &str; }").is_empty());
    assert!(statics("fn f() -> &'static str { x } struct A(&'static [u8]);").is_empty());
}
const VIEW_TREES: [&str; 7] = [
    "guide",
    "kit",
    "library_ui",
    "playback",
    "screens",
    "shell",
    "wiring",
];
const FEATURE_TREES: [&str; 4] = ["guide", "playback", "library_ui", "screens"];

/// Existing lateral dependencies across all four feature trees (`guide`,
/// `playback`, `library_ui`, `screens`). Remove rows as features convert to
/// stores and routes.
const CROSS_SCREEN_IMPORTS: &[(&str, &str)] = &[
    ("guide/grid.rs", "playback::browse_playback"),
    ("guide/grid/pan.rs", "playback::browse_playback"),
    ("guide/header.rs", "playback::panels"),
    ("guide/header.rs", "playback::play_bar"),
    ("guide/rail.rs", "playback::panels"),
    ("playback/archive_playback.rs", "guide::favorites"),
    ("playback/archive_playback.rs", "guide::unix_of"),
    ("playback/browse_playback.rs", "guide::Pane"),
    ("playback/browse_playback.rs", "guide::favorites"),
    ("playback/browse_playback.rs", "guide::lists"),
    ("playback/browse_playback.rs", "guide::timeline"),
    ("playback/external_player.rs", "guide::clock"),
    ("playback/external_player.rs", "guide::unix_of"),
    ("playback/multiview.rs", "guide::lists"),
    ("playback/multiview_picker.rs", "guide::clock"),
    ("playback/multiview_picker.rs", "guide::favorites"),
    ("playback/multiview_picker.rs", "guide::listing_labels"),
    ("playback/multiview_picker.rs", "guide::lists"),
    ("playback/multiview_picker.rs", "guide::missing_favorites"),
    ("playback/multiview_view.rs", "guide::lists"),
    ("playback/panels.rs", "guide::Pane"),
    ("playback/panels.rs", "guide::lists"),
    ("playback/panels.rs", "guide::rail"),
    ("playback/play_bar.rs", "guide::favorites"),
    ("playback/play_bar/info.rs", "guide::clock"),
    ("playback/play_bar/info.rs", "guide::listing_labels"),
    ("playback/play_bar/info.rs", "guide::lists"),
    ("playback/play_bar/progress.rs", "guide::Program"),
    ("playback/play_bar/progress.rs", "guide::clock"),
    ("playback/player.rs", "guide::Schedule"),
    ("playback/player.rs", "guide::clock"),
    ("playback/player.rs", "guide::favorites"),
    ("playback/player.rs", "guide::lists"),
    ("playback/player.rs", "guide::unix_of"),
    ("playback/player/resume.rs", "guide::favorites"),
    ("playback/player/resume.rs", "guide::lists"),
    ("playback/player_keys.rs", "guide::favorites"),
    ("playback/player_keys.rs", "guide::lists"),
    ("playback/player_panels.rs", "guide::clock"),
    ("playback/player_panels.rs", "guide::unix_of"),
    ("playback/player_panels/card.rs", "guide::Airing"),
    ("playback/player_panels/card.rs", "guide::Program"),
    ("playback/player_panels/card.rs", "guide::clock"),
    ("playback/player_panels/card.rs", "guide::grid"),
    ("playback/player_panels/card.rs", "guide::listing_labels"),
    ("playback/player_panels/card.rs", "guide::lists"),
    ("playback/player_windows.rs", "guide::lists"),
    (
        "playback/player_windows.rs",
        "library_ui::organization_view",
    ),
    ("playback/player_windows.rs", "screens::channels_view"),
    ("playback/player_windows.rs", "screens::parental_view"),
    ("playback/player_windows.rs", "screens::search_view"),
    ("playback/seek.rs", "guide::clock"),
    ("playback/seek.rs", "guide::unix_of"),
    ("playback/touch_zap.rs", "guide::listing_labels"),
    ("playback/video.rs", "guide::unix_of"),
];

fn host_file(name: &str) -> bool {
    name == "host.rs" || name.starts_with("host/")
}

fn file_name(root: &Path, file: &Path) -> String {
    file.strip_prefix(root)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}

/// Test harnesses can instantiate the application to exercise real host
/// adapters. Skip those modules when checking production dependencies.
fn shipped(source: &str) -> String {
    let mut lines = source.lines().peekable();
    let mut result = String::new();
    while let Some(line) = lines.next() {
        let attribute = line.trim();
        if attribute.starts_with("#[cfg(") {
            let mut cfg = attribute.to_owned();
            while !cfg.ends_with(']') {
                let Some(continuation) = lines.next() else {
                    break;
                };
                cfg.push_str(continuation.trim());
            }
            let test = cfg == "#[cfg(test)]" || cfg.starts_with("#[cfg(all(test,");
            if test
                && lines
                    .peek()
                    .is_some_and(|next| next.trim_start().starts_with("mod "))
            {
                let mut depth = 0isize;
                for line in lines.by_ref() {
                    depth +=
                        line.matches('{').count() as isize - line.matches('}').count() as isize;
                    if depth <= 0 {
                        break;
                    }
                }
                continue;
            }
            result.push_str(&cfg);
        } else {
            result.push_str(line);
        }
        result.push('\n');
    }
    result
}

fn is_word(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_'
}

fn tokens(mut source: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        source = source.trim_start();
        let first = source.chars().next()?;
        let length = if is_word(first) {
            source
                .find(|character| !is_word(character))
                .unwrap_or(source.len())
        } else if source.starts_with("::") {
            2
        } else {
            first.len_utf8()
        };
        let (token, rest) = source.split_at(length);
        source = rest;
        Some(token)
    })
}

/// Expand use trees as well as ordinary paths so aliases, groups and globs
/// cannot hide an import. Qualified calls have the same boundary as imports.
fn paths_from<'a>(source: &'a str, root: &str) -> BTreeSet<Vec<&'a str>> {
    let tokens: Vec<_> = tokens(source).collect();
    let mut paths = BTreeSet::new();
    for (at, pair) in tokens.windows(2).enumerate() {
        if pair == [root, "::"] {
            expand_path(&tokens, &mut (at + 2), &mut Vec::new(), &mut paths);
        }
    }
    paths
}

fn expand_path<'a>(
    tokens: &[&'a str],
    at: &mut usize,
    prefix: &mut Vec<&'a str>,
    paths: &mut BTreeSet<Vec<&'a str>>,
) {
    let Some(&component) = tokens.get(*at) else {
        return;
    };
    *at += 1;
    if component == "{" {
        while tokens.get(*at).is_some_and(|token| *token != "}") {
            expand_path(tokens, at, prefix, paths);
            if tokens.get(*at) == Some(&"as") {
                *at += 2;
            }
            if tokens.get(*at) != Some(&",") {
                break;
            }
            *at += 1;
        }
        if tokens.get(*at) == Some(&"}") {
            *at += 1;
        }
    } else if component == "*" || component.chars().next().is_some_and(is_word) {
        prefix.push(component);
        if tokens.get(*at) == Some(&"::") {
            *at += 1;
            // Skip turbofish generic arguments `::<...>` so `a::b::<T>::c` or
            // `a::b::<T>()` retains its path.
            if tokens.get(*at) == Some(&"<") {
                let mut angle = 1usize;
                *at += 1;
                while *at < tokens.len() && angle > 0 {
                    match tokens[*at] {
                        "<" => angle += 1,
                        ">" if tokens.get(at.saturating_sub(1)) != Some(&"-") => angle -= 1,
                        _ => {}
                    }
                    *at += 1;
                }
                if tokens.get(*at) == Some(&"::") {
                    *at += 1;
                    expand_path(tokens, at, prefix, paths);
                } else {
                    paths.insert(prefix.clone());
                }
            } else {
                expand_path(tokens, at, prefix, paths);
            }
        } else {
            paths.insert(prefix.clone());
        }
        prefix.pop();
    }
}

fn is_module_in(root: &Path, tree: &str, name: &str) -> bool {
    if !name.chars().next().is_some_and(|c| c.is_ascii_lowercase()) {
        return false;
    }
    let module = root.join(tree).join(name);
    module.with_extension("rs").is_file() || module.join("mod.rs").is_file()
}

fn is_view_dependency(root: &Path, name: &str) -> bool {
    matches!(
        name,
        "*" | "self"
            | "App"
            | "Ui"
            | "SharedUi"
            | "GuideUi"
            | "PlaybackUi"
            | "ChromeUi"
            | "ScreensUi"
            | "ViewMode"
            | "Playback"
            | "debug_overlay"
            | "schedule"
    ) || VIEW_TREES
        .into_iter()
        .any(|tree| name == tree || is_module_in(root, tree, name))
}

/// Root private imports are visible to descendants. Check short crate paths
/// and relative paths that climb from the current file to the crate root.
fn rooted_paths<'a>(source: &'a str, file: &str) -> BTreeSet<Vec<&'a str>> {
    let mut absolute = paths_from(source, "crate");
    let depth = file
        .strip_suffix("/mod.rs")
        .unwrap_or(file)
        .split('/')
        .count();
    for path in paths_from(source, "super") {
        let parents = path.iter().take_while(|part| **part == "super").count() + 1;
        if parents >= depth && parents <= path.len() {
            absolute.insert(path[parents - 1..].to_vec());
        }
    }
    absolute
}

#[test]
fn host_has_no_view_or_wiring_dependency() {
    let (root, files) = app_sources();
    for file in files {
        let name = file_name(&root, &file);
        if !host_file(&name) || name.ends_with("/tests.rs") {
            continue;
        }
        let source = shipped(&code(&file));
        for path in rooted_paths(&source, &name) {
            assert!(
                path != ["runtime"] && !is_view_dependency(&root, path[0]),
                "{name} depends on application path {}",
                path.join("::")
            );
        }
    }
}

#[test]
fn native_adapters_and_package_update_operations_live_in_the_host() {
    let (root, files) = app_sources();
    for file in files {
        let name = file_name(&root, &file);
        if host_file(&name) || name == "main.rs" || name.ends_with("/tests.rs") {
            continue;
        }
        let source = shipped(&code(&file));
        for word in source.split(|character| !is_word(character)) {
            assert!(
                !word.starts_with("nsh_platform_")
                    && !matches!(
                        word,
                        "jni"
                            | "objc2"
                            | "block2"
                            | "dbus"
                            | "dbus_secret_service"
                            | "keyring"
                            | "iptv_cast"
                            | "iptv_net"
                            | "iptv_web"
                            | "iptv_store_sqlite"
                    ),
                "{name} names host adapter {word}"
            );
        }
        for scope in ["iptv_runtime", "runtime"] {
            assert!(
                !paths_from(&source, scope)
                    .iter()
                    .any(|path| path.first() == Some(&"app_updates")),
                "{name} must use the host facade for package update operations"
            );
        }
    }
}

#[test]
fn direct_screen_imports_follow_the_shrink_only_list() {
    let (root, files) = app_sources();
    let mut found = BTreeSet::new();
    for file in files {
        let name = file_name(&root, &file);
        if name.ends_with("/tests.rs") {
            continue;
        }
        let Some((tree, _)) = name.split_once('/') else {
            continue;
        };
        if !FEATURE_TREES.contains(&tree) {
            continue;
        }
        let source = shipped(&code(&file));
        for path in rooted_paths(&source, &name) {
            let first = path[0];
            for &other in &FEATURE_TREES {
                if other == tree {
                    continue;
                }
                let module = if first == other {
                    path.get(1).copied().unwrap_or("*")
                } else if is_module_in(&root, other, first) {
                    first
                } else {
                    continue;
                };
                assert!(
                    !matches!(module, "*" | "self"),
                    "{name} imports all of {other}"
                );
                found.insert((name.clone(), format!("{other}::{module}")));
            }
        }
    }
    let expected = CROSS_SCREEN_IMPORTS
        .iter()
        .map(|(file, module)| (file.to_string(), module.to_string()))
        .collect();
    assert_eq!(found, expected);
}

#[test]
fn grouped_and_aliased_paths_expose_their_dependencies() {
    let source = "
        use crate::{host::{self, Path}, screens::{settings_view as settings, *}, Ui};
        use super::super::wiring::{data::catalog, runtime::Runtime};
        let status = crate :: playback :: video :: has_source(0);
        #[cfg(test)]
        mod tests { use crate::App; }
    ";
    let source = shipped(source);
    assert_eq!(
        paths_from(&source, "crate"),
        BTreeSet::from([
            vec!["host", "self"],
            vec!["host", "Path"],
            vec!["screens", "settings_view"],
            vec!["screens", "*"],
            vec!["Ui"],
            vec!["playback", "video", "has_source"],
        ])
    );
    assert!(paths_from(&source, "super").contains(&vec!["super", "wiring", "data", "catalog"]));
}

/// Value types from `iptv_import` that UI code may name outside `src/host/`.
/// Operations (such as `stalker_link`) belong in `iptv-runtime`.
const IMPORT_VALUES_OUTSIDE_HOST: &[&str] = &["CancelToken"];

/// Known intentional exception: artwork downloads use `Network::client` directly.
const IMPORT_FETCH_EXCEPTIONS: &[&str] = &["kit/content_image.rs"];

#[test]
fn domain_import_operations_stay_outside_views() {
    let (root, files) = app_sources();
    for file in files {
        let name = file_name(&root, &file);
        if host_file(&name) || name.ends_with("/tests.rs") {
            continue;
        }
        let source = shipped(&code(&file));
        let token_list: Vec<_> = tokens(&source).collect();
        for (at, &token) in token_list.iter().enumerate() {
            if token == "iptv_import" && token_list.get(at + 1) != Some(&"::") {
                panic!(
                    "{name} aliases or imports bare `iptv_import`; move provider I/O operations into iptv-runtime"
                );
            }
        }
        for path in paths_from(&source, "iptv_import") {
            let item = path.first().copied().unwrap_or("");
            if IMPORT_VALUES_OUTSIDE_HOST.contains(&item) {
                continue;
            }
            if item == "Fetch" && IMPORT_FETCH_EXCEPTIONS.contains(&name.as_str()) {
                continue;
            }
            panic!(
                "{name} names iptv_import::{}; move provider I/O operations into iptv-runtime",
                path.join("::")
            );
        }
    }
}

#[test]
fn host_cannot_reach_views_through_root_imports() {
    let (root, _) = app_sources();
    for (file, source) in [
        ("host.rs", "use super::{App as Root};"),
        ("host/bridge.rs", "use super::super::i18n::tr;"),
        ("host/bridge.rs", "use crate::{settings_view as screen};"),
        ("host/bridge.rs", "let _ = crate::runtime();"),
    ] {
        assert!(
            rooted_paths(source, file)
                .iter()
                .any(|path| path == &["runtime"] || is_view_dependency(&root, path[0]))
        );
    }
    assert!(is_module_in(&root, "screens", "parental_view"));
}

/// Shrink-only per-tree counts of shipped functions in `crates/iptv-app/src/**`
/// taking the whole `Ui` (`: Ui` or `: &Ui`). Each lane lowers only its own
/// tree's entry; the sum is the trend total.
const UI_PARAMETER_LIMITS: &[(&str, usize)] = &[
    ("crate", 0),
    ("guide", 0),
    ("host", 0),
    ("kit", 0),
    ("library_ui", 0),
    ("playback", 0),
    ("root", 0),
    ("screens", 0),
    ("shell", 0),
    ("stores", 0),
    ("wiring", 0),
];

/// Exact-match, shrink-only count of shipped functions taking an `Owner`
/// parameter per top-level tree (including multi-line signatures and qualified
/// paths). Tracks the handle that replaced `Ui` so unconverted pages shrink as
/// they move to taking their own store.
const OWNER_PARAMETER_LIMITS: &[(&str, usize)] = &[
    ("crate", 0),
    ("guide", 82),
    ("host", 0),
    ("kit", 0),
    ("library_ui", 0),
    ("playback", 352),
    ("root", 438),
    ("screens", 0),
    ("shell", 82),
    ("stores", 2),
    ("wiring", 30),
];

/// Exact-match, shrink-only count of `root::…(` call sites from outside `root/`
/// per top-level tree. Tracks forwarder reach so unconverted pages shrink as
/// they talk directly to their own store.
const ROOT_CALL_SITE_LIMITS: &[(&str, usize)] = &[
    ("crate", 0),
    ("guide", 235),
    ("host", 0),
    ("kit", 0),
    ("library_ui", 0),
    ("playback", 1001),
    ("root", 0),
    ("screens", 0),
    ("shell", 366),
    ("stores", 0),
    ("wiring", 107),
];

fn parameter_type_functions(source: &str, target_type: &str, allow_any_path: bool) -> usize {
    let tokens: Vec<_> = tokens(source).collect();
    let mut count = 0usize;
    let mut i = 0usize;
    while i < tokens.len() {
        if tokens[i] != "fn" {
            i += 1;
            continue;
        }
        // Require a function name identifier (excludes `fn(Ui)` pointer types).
        let Some(&name) = tokens.get(i + 1) else {
            break;
        };
        if !name.chars().next().is_some_and(is_word) {
            i += 1;
            continue;
        }
        i += 2;
        if tokens.get(i) == Some(&"<") {
            let mut angle = 0usize;
            while i < tokens.len() {
                match tokens[i] {
                    "<" => angle += 1,
                    ">" if tokens.get(i.saturating_sub(1)) != Some(&"-") => {
                        angle -= 1;
                        if angle == 0 {
                            i += 1;
                            break;
                        }
                    }
                    ";" | "{" => break,
                    _ => {}
                }
                i += 1;
            }
        }
        if tokens.get(i) != Some(&"(") {
            continue;
        }
        let mut paren = 0usize;
        let mut angle = 0usize;
        let mut takes_target = false;
        while i < tokens.len() {
            match tokens[i] {
                "(" => paren += 1,
                ")" => {
                    paren -= 1;
                    if paren == 0 {
                        i += 1;
                        break;
                    }
                }
                "<" if paren == 1 => angle += 1,
                ">" if paren == 1 => angle = angle.saturating_sub(1),
                ":" if paren == 1 && angle == 0 => {
                    let mut j = i + 1;
                    if tokens.get(j) == Some(&"&") {
                        j += 1;
                        if tokens.get(j) == Some(&"'") {
                            j += 2;
                        }
                        if tokens.get(j) == Some(&"mut") {
                            j += 1;
                        }
                    }
                    if allow_any_path {
                        if tokens.get(j) == Some(&"::") {
                            j += 1;
                        }
                        while tokens
                            .get(j)
                            .is_some_and(|t| t.chars().next().is_some_and(is_word))
                            && tokens.get(j + 1) == Some(&"::")
                        {
                            j += 2;
                        }
                    } else {
                        while matches!(tokens.get(j), Some(&"crate" | &"super"))
                            && tokens.get(j + 1) == Some(&"::")
                        {
                            j += 2;
                        }
                    }
                    if tokens.get(j) == Some(&target_type)
                        && matches!(tokens.get(j + 1), Some(&"," | &")"))
                    {
                        takes_target = true;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        if takes_target {
            count += 1;
        }
    }
    count
}

fn ui_parameter_functions(source: &str) -> usize {
    parameter_type_functions(source, "Ui", false)
}

fn owner_parameter_functions(source: &str) -> usize {
    parameter_type_functions(source, "Owner", true)
}

fn root_call_sites(source: &str) -> usize {
    let tokens: Vec<_> = tokens(source).collect();
    let mut count = 0usize;
    let mut i = 0usize;
    while i < tokens.len() {
        if tokens[i] == "root" && tokens.get(i + 1) == Some(&"::") {
            let mut j = i + 2;
            while tokens
                .get(j)
                .is_some_and(|t| t.chars().next().is_some_and(is_word))
            {
                j += 1;
                if tokens.get(j) == Some(&"::") {
                    j += 1;
                    if tokens.get(j) == Some(&"<") {
                        let mut angle = 0usize;
                        while j < tokens.len() {
                            match tokens[j] {
                                "<" => angle += 1,
                                ">" if tokens.get(j.saturating_sub(1)) != Some(&"-") => {
                                    angle -= 1;
                                    if angle == 0 {
                                        j += 1;
                                        break;
                                    }
                                }
                                ";" | "{" => break,
                                _ => {}
                            }
                            j += 1;
                        }
                        break;
                    }
                } else {
                    break;
                }
            }
            if tokens.get(j) == Some(&"(") {
                count += 1;
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    count
}

#[test]
fn ui_parameter_count_only_shrinks() {
    let (root, files) = app_sources();
    let mut actual: BTreeMap<&'static str, usize> =
        ALL_TREES.iter().map(|&tree| (tree, 0usize)).collect();
    for file in &files {
        let name = file_name(&root, file);
        if name.ends_with("/tests.rs") {
            continue;
        }
        *actual.entry(top_level_tree(&name)).or_default() +=
            ui_parameter_functions(&shipped(&code(file)));
    }
    assert_tree_limits(
        actual,
        UI_PARAMETER_LIMITS,
        "shipped functions taking whole `Ui` (UI_PARAMETER_LIMITS)",
    );
}

#[test]
fn owner_parameter_count_only_shrinks() {
    let (root, files) = app_sources();
    let mut actual: BTreeMap<&'static str, usize> =
        ALL_TREES.iter().map(|&tree| (tree, 0usize)).collect();
    for file in &files {
        let name = file_name(&root, file);
        if name.ends_with("/tests.rs") {
            continue;
        }
        *actual.entry(top_level_tree(&name)).or_default() +=
            owner_parameter_functions(&shipped(&code(file)));
    }
    assert_tree_limits(
        actual,
        OWNER_PARAMETER_LIMITS,
        "shipped functions taking `Owner` (OWNER_PARAMETER_LIMITS)",
    );
}

#[test]
fn root_call_site_count_only_shrinks() {
    let (root, files) = app_sources();
    let mut actual: BTreeMap<&'static str, usize> =
        ALL_TREES.iter().map(|&tree| (tree, 0usize)).collect();
    for file in &files {
        let name = file_name(&root, file);
        if name.ends_with("/tests.rs") || top_level_tree(&name) == "root" {
            continue;
        }
        *actual.entry(top_level_tree(&name)).or_default() += root_call_sites(&shipped(&code(file)));
    }
    assert_tree_limits(
        actual,
        ROOT_CALL_SITE_LIMITS,
        "shipped `root::` call sites outside `root/` (ROOT_CALL_SITE_LIMITS)",
    );
}

/// Ambient service facades in `wiring/` that `kit/**` building blocks may read
/// (reactive settings, device reports, and the runtime handle). Dispatch and
/// feature glue (`wiring::navigation`, `wiring::data`, `wiring::runtime_events`,
/// `wiring::tasks`, …) stay forbidden from `kit/**`.
const KIT_WIRING_SERVICES: &[&str] = &["device", "runtime_owner", "settings"];

#[test]
fn kit_has_no_feature_shell_or_dispatch_wiring_dependency() {
    let (root, files) = app_sources();
    for file in files {
        let name = file_name(&root, &file);
        if !name.starts_with("kit/") || name.ends_with("/tests.rs") {
            continue;
        }
        let source = shipped(&code(&file));
        for path in rooted_paths(&source, &name) {
            let first = path[0];
            for forbidden in FEATURE_TREES.into_iter().chain(["shell"]) {
                assert!(
                    first != forbidden && !is_module_in(&root, forbidden, first),
                    "{name} depends on {forbidden} via {}",
                    path.join("::")
                );
            }
            if first == "wiring" {
                let submodule = path.get(1).copied().unwrap_or("*");
                assert!(
                    KIT_WIRING_SERVICES.contains(&submodule),
                    "{name} depends on wiring::{submodule} (only {KIT_WIRING_SERVICES:?} are allowed in kit/)"
                );
            } else {
                assert!(
                    !is_module_in(&root, "wiring", first),
                    "{name} depends on wiring via root alias {}",
                    path.join("::")
                );
            }
        }
    }
    // Keep the ambient wiring facades themselves free of feature trees and shell
    // so `kit/` cannot transitively depend on them.
    for service in KIT_WIRING_SERVICES {
        let name = format!("wiring/{service}.rs");
        let source = shipped(&code(&root.join(&name)));
        for path in rooted_paths(&source, &name) {
            let first = path[0];
            for forbidden in FEATURE_TREES.into_iter().chain(["shell"]) {
                assert!(
                    first != forbidden && !is_module_in(&root, forbidden, first),
                    "{name} (used by kit/) depends on {forbidden} via {}",
                    path.join("::")
                );
            }
        }
    }
}

#[test]
fn feature_trees_never_name_shell() {
    let (root, files) = app_sources();
    for file in files {
        let name = file_name(&root, &file);
        let Some((tree, _)) = name.split_once('/') else {
            continue;
        };
        if !FEATURE_TREES.contains(&tree) || name.ends_with("/tests.rs") {
            continue;
        }
        let source = shipped(&code(&file));
        for path in rooted_paths(&source, &name) {
            let first = path[0];
            assert!(
                first != "shell" && !is_module_in(&root, "shell", first),
                "{name} names shell via {}; route through wiring::navigation instead",
                path.join("::")
            );
        }
    }
}

#[test]
fn ui_parameter_counter_handles_refs_paths_generics_and_tests() {
    let source = "
        fn takes_value(ui: Ui) {}
        fn takes_ref(ui: &Ui, other: usize) {}
        fn takes_crate_path<T: Fn(Ui)>(ui: crate::Ui, cb: T) {}
        fn takes_sub_handle(screens: ScreensUi) {}
        fn takes_fn_ptr(cb: fn(Ui)) {}
        #[cfg(test)]
        mod tests {
            fn test_helper(ui: Ui) {}
        }
    ";
    assert_eq!(ui_parameter_functions(&shipped(source)), 3);
}

fn rust_tokens(source: &str) -> Vec<&str> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Line comment.
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        // Nested block comment.
        if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i += 2;
            let mut depth = 1usize;
            while i + 1 < bytes.len() && depth > 0 {
                if bytes[i] == b'/' && bytes[i + 1] == b'*' {
                    depth += 1;
                    i += 2;
                } else if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            continue;
        }
        // Raw string literal: r"...", r#"..."#, br"...", br#"..."#
        let raw_start = if b == b'r' {
            Some(i + 1)
        } else if b == b'b' && bytes.get(i + 1) == Some(&b'r') {
            Some(i + 2)
        } else {
            None
        };
        if let Some(mut j) = raw_start {
            let mut hashes = 0usize;
            while bytes.get(j) == Some(&b'#') {
                hashes += 1;
                j += 1;
            }
            if bytes.get(j) == Some(&b'"') {
                j += 1;
                while j < bytes.len() {
                    if bytes[j] == b'"' {
                        let mut k = j + 1;
                        let mut matched = 0usize;
                        while matched < hashes && bytes.get(k) == Some(&b'#') {
                            matched += 1;
                            k += 1;
                        }
                        if matched == hashes {
                            j = k;
                            break;
                        }
                    }
                    j += 1;
                }
                out.push("\"\"");
                i = j;
                continue;
            }
        }
        // Normal or byte string literal.
        let str_start = if b == b'"' {
            Some(i + 1)
        } else if b == b'b' && bytes.get(i + 1) == Some(&b'"') {
            Some(i + 2)
        } else {
            None
        };
        if let Some(mut j) = str_start {
            while j < bytes.len() {
                if bytes[j] == b'\\' {
                    j += 2;
                } else if bytes[j] == b'"' {
                    j += 1;
                    break;
                } else {
                    j += 1;
                }
            }
            out.push("\"\"");
            i = j;
            continue;
        }
        // Character literal (not a lifetime like `'a`).
        if b == b'\'' {
            if bytes.get(i + 1) == Some(&b'\\') {
                let mut j = i + 2;
                while j < bytes.len() && bytes[j] != b'\'' {
                    j += 1;
                }
                out.push("''");
                i = (j + 1).min(bytes.len());
                continue;
            }
            if let Some(ch) = source[i + 1..].chars().next() {
                let end = i + 1 + ch.len_utf8();
                if bytes.get(end) == Some(&b'\'') {
                    out.push("''");
                    i = end + 1;
                    continue;
                }
            }
        }
        let ch = source[i..].chars().next().unwrap();
        if is_word(ch) {
            let start = i;
            i += ch.len_utf8();
            while i < bytes.len() {
                let next = source[i..].chars().next().unwrap();
                if is_word(next) {
                    i += next.len_utf8();
                } else {
                    break;
                }
            }
            out.push(&source[start..i]);
        } else if source[i..].starts_with("::") {
            out.push("::");
            i += 2;
        } else {
            let len = ch.len_utf8();
            out.push(&source[i..i + len]);
            i += len;
        }
    }
    out
}

/// The `[start, end)` token span of each argument of the call whose `(` is
/// at `open`. A closure's own `|a, b|` parameters split like arguments; the
/// predicates this reads take one.
fn call_arguments(tokens: &[&str], open: usize) -> Vec<(usize, usize)> {
    let mut args = Vec::new();
    let mut depth = 0usize;
    let mut start = open + 1;
    for (j, &token) in tokens.iter().enumerate().skip(open) {
        match token {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => {
                depth -= 1;
                if depth == 0 {
                    if start < j {
                        args.push((start, j));
                    }
                    return args;
                }
            }
            "," if depth == 1 => {
                args.push((start, j));
                start = j + 1;
            }
            _ => {}
        }
    }
    args
}

/// The index of the token that closes the group opened at `open`.
fn group_end(tokens: &[&str], open: usize) -> usize {
    let mut depth = 0usize;
    for (j, &token) in tokens.iter().enumerate().skip(open) {
        match token {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => {
                depth -= 1;
                if depth == 0 {
                    return j;
                }
            }
            _ => {}
        }
    }
    tokens.len()
}

/// Whether `body` reads `name` (not as a field: `x.name`).
fn reads(body: &[&str], name: &str) -> bool {
    name != "_"
        && body
            .iter()
            .enumerate()
            .any(|(idx, &tok)| tok == name && (idx == 0 || body[idx - 1] != "."))
}

/// For `arg`, a closure (`|s| …`, `move |s: &Screen| …`): its first
/// parameter's name and its body. `None` when `arg` is no closure.
fn closure_parts<'t, 'a>(arg: &'t [&'a str]) -> Option<(&'a str, &'t [&'a str])> {
    let k = usize::from(arg.first() == Some(&"move"));
    if arg.get(k) != Some(&"|") {
        return None;
    }
    let params_start = k + 1;
    let mut angle_depth = 0usize;
    let mut group_depth = 0usize;
    let mut close = None;
    for (p, &token) in arg.iter().enumerate().skip(params_start) {
        match token {
            "<" => angle_depth += 1,
            ">" if angle_depth > 0 => angle_depth -= 1,
            "(" | "[" | "{" => group_depth += 1,
            ")" | "]" | "}" if group_depth > 0 => group_depth -= 1,
            "|" if angle_depth == 0 && group_depth == 0 => {
                close = Some(p);
                break;
            }
            _ => {}
        }
    }
    let close = close?;
    let name = arg[params_start..close]
        .iter()
        .take_while(|&&tok| tok != ":" && tok != ",")
        .copied()
        .find(|&tok| tok != "mut" && tok != "ref" && tok.chars().next().is_some_and(is_word))?;
    Some((name, &arg[close + 1..]))
}

/// For `arg`, a closure: whether it never reads its parameter. `None` when
/// `arg` is no closure.
fn closure_ignores_parameter(arg: &[&str]) -> Option<bool> {
    closure_parts(arg).map(|(name, body)| !reads(body, name))
}

/// The closure a factory's `body` returns: the last closure (`|…|` or
/// `move |…|`) that starts a statement of the body itself, or follows
/// `return` there; closures nested in calls (`iter().filter(|r| …)`) are
/// not it. Its verdict, as [`closure_ignores_parameter`] gives it.
fn returned_closure_ignores_parameter(body: &[&str]) -> Option<bool> {
    let body = match body {
        ["{", .., "}"] if group_end(body, 0) == body.len() - 1 => &body[1..body.len() - 1],
        _ => body,
    };
    let mut depth = 0usize;
    let mut returned = None;
    for (i, &token) in body.iter().enumerate() {
        let statement = i == 0 || matches!(body[i - 1], ";" | "return");
        let starts = token == "move" && body.get(i + 1) == Some(&"|")
            || token == "|" && body.get(i + 1) != Some(&"|");
        if depth == 0 && statement && starts {
            returned = Some(i);
        }
        match token {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    closure_ignores_parameter(&body[returned?..])
}

/// A `fn` item in a test source.
struct FnItem<'a> {
    name: &'a str,
    /// Its parameters' names (`self` for a receiver).
    params: Vec<&'a str>,
    /// Its body's token span, braces excluded.
    body: (usize, usize),
}

fn fn_items<'a>(tokens: &[&'a str]) -> Vec<FnItem<'a>> {
    let mut items = Vec::new();
    for i in 0..tokens.len().saturating_sub(2) {
        if tokens[i] != "fn" || !tokens[i + 1].chars().next().is_some_and(is_word) {
            continue;
        }
        let mut j = i + 2;
        if tokens.get(j) == Some(&"<") {
            // Generics; `->` inside (`F: Fn(&Screen) -> bool`) closes none.
            let mut depth = 0usize;
            while j < tokens.len() {
                match tokens[j] {
                    "<" => depth += 1,
                    ">" if tokens[j - 1] != "-" => {
                        depth -= 1;
                        if depth == 0 {
                            j += 1;
                            break;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
        }
        if tokens.get(j) != Some(&"(") {
            continue;
        }
        let params = call_arguments(tokens, j)
            .into_iter()
            .map(|(start, end)| {
                tokens[start..end]
                    .iter()
                    .copied()
                    .take_while(|&tok| tok != ":")
                    .find(|&tok| {
                        tok != "mut" && tok != "ref" && tok.chars().next().is_some_and(is_word)
                    })
                    .unwrap_or("_")
            })
            .collect();
        let mut k = group_end(tokens, j) + 1;
        while k < tokens.len() && tokens[k] != "{" && tokens[k] != ";" {
            k += 1;
        }
        if tokens.get(k) != Some(&"{") {
            continue;
        }
        items.push(FnItem {
            name: tokens[i + 1],
            params,
            body: (k + 1, group_end(tokens, k)),
        });
    }
    items
}

/// What a predicate handed to a wait is, as far as the scan can tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Predicate {
    /// It reads the screen it is given.
    Reads,
    /// It never reads the screen it is given.
    Ignores,
    /// It is the enclosing function's parameter at this index: the
    /// function hands its callers' predicates on.
    Forwards(usize),
    /// Neither a closure nor a name the scan resolves.
    Unknown,
}

/// A test source, tokenized, with its `fn` items.
struct Scanned<'a> {
    name: String,
    tokens: Vec<&'a str>,
    fns: Vec<FnItem<'a>>,
}

impl<'a> Scanned<'a> {
    fn new(name: String, source: &'a str) -> Self {
        let tokens = rust_tokens(source);
        let fns = fn_items(&tokens);
        Self { name, tokens, fns }
    }

    /// The innermost `fn` whose body holds token `at`.
    fn enclosing(&self, at: usize) -> Option<&FnItem<'a>> {
        self.fns
            .iter()
            .filter(|item| item.body.0 <= at && at < item.body.1)
            .min_by_key(|item| item.body.1 - item.body.0)
    }

    /// The initializer span of the last `let <name> = …;` before `at` in
    /// the function that holds `at`.
    fn binding(&self, name: &str, at: usize) -> Option<(usize, usize)> {
        let from = self.enclosing(at).map_or(0, |item| item.body.0);
        let tokens = &self.tokens;
        (from..at).rev().find_map(|i| {
            let named = if tokens.get(i + 1) == Some(&"mut") {
                i + 2
            } else {
                i + 1
            };
            (tokens[i] == "let"
                && tokens.get(named) == Some(&name)
                && tokens.get(named + 1) == Some(&"=")
                && tokens.get(named + 2) != Some(&"="))
            .then(|| {
                let start = named + 2;
                let mut depth = 0usize;
                let mut end = start;
                while end < tokens.len() {
                    match tokens[end] {
                        "(" | "[" | "{" => depth += 1,
                        ")" | "]" | "}" => depth = depth.saturating_sub(1),
                        ";" if depth == 0 => break,
                        _ => {}
                    }
                    end += 1;
                }
                (start, end)
            })
        })
    }
}

/// What the predicate at `span` of `file` is: a closure; a `let` closure in
/// the same function; a `fn` taking the screen; a call of a `let` closure or
/// `fn` that returns one (`open(true)`); or the enclosing function's
/// parameter, handed on.
fn predicate(files: &[Scanned<'_>], file: usize, span: (usize, usize)) -> Predicate {
    let scanned = &files[file];
    let arg = &scanned.tokens[span.0..span.1];
    if let Some(ignores) = closure_ignores_parameter(arg) {
        return if ignores {
            Predicate::Ignores
        } else {
            Predicate::Reads
        };
    }
    // A path (`a::b::name`), or a call of one (`name(true)`).
    let mut n = 0;
    while n < arg.len() && (arg[n] == "::" || arg[n].chars().next().is_some_and(is_word)) {
        n += 1;
    }
    if n == 0 || arg[n - 1] == "::" {
        return Predicate::Unknown;
    }
    let name = arg[n - 1];
    let call = match arg.get(n) {
        None => false,
        Some(&"(") if group_end(arg, n) + 1 == arg.len() => true,
        Some(_) => return Predicate::Unknown,
    };
    let verdict = |ignores: Option<bool>| match ignores {
        Some(true) => Predicate::Ignores,
        Some(false) => Predicate::Reads,
        None => Predicate::Unknown,
    };
    if n == 1 {
        if let Some((start, end)) = scanned.binding(name, span.0) {
            let init = &scanned.tokens[start..end];
            return if call {
                verdict(
                    closure_parts(init)
                        .and_then(|(_, body)| returned_closure_ignores_parameter(body)),
                )
            } else {
                verdict(closure_ignores_parameter(init))
            };
        }
        if !call
            && let Some(index) = scanned
                .enclosing(span.0)
                .and_then(|item| item.params.iter().position(|&param| param == name))
        {
            return Predicate::Forwards(index);
        }
    }
    // A bare name is a `fn` of this file (else it may name anything: a
    // pattern binding, a `let` with a type, an import); a path's last
    // segment, one of any file's.
    let item = files
        .iter()
        .enumerate()
        .filter(|&(at, _)| n > 1 || at == file)
        .flat_map(|(at, scanned)| scanned.fns.iter().map(move |item| (at, item)))
        .filter(|(_, item)| item.name == name)
        .min_by_key(|&(at, _)| at != file);
    let Some((at, item)) = item else {
        return Predicate::Unknown;
    };
    let body = &files[at].tokens[item.body.0..item.body.1];
    if call {
        return verdict(returned_closure_ignores_parameter(body));
    }
    match item.params.iter().find(|&&param| param != "self") {
        Some(param) if reads(body, param) => Predicate::Reads,
        Some(_) => Predicate::Ignores,
        None => Predicate::Unknown,
    }
}

/// The waits in `files` whose screen predicate never reads the screen
/// (`Headless::wait_until` looks again only when a batch comes), and those
/// whose predicate the scan cannot resolve; as `file: what` lines.
///
/// Followed: closures, `let` closures in the same function, `fn` items that
/// take the screen, calls of a `let` closure or `fn` that returns a closure,
/// and helpers that hand a predicate parameter on to `wait_until` (their
/// callers' arguments are checked in turn). Not followed: predicates kept in
/// struct fields or collections, or built by a call whose closure is not
/// the first in its body; those report as unresolved.
fn screen_ignoring_waits(files: &[Scanned<'_>]) -> (Vec<String>, Vec<String>) {
    // Waits: (callee, index of the predicate among its arguments, whether
    // it is called as a method, so `self` is no argument).
    let mut waits: Vec<(String, usize, bool)> = vec![("wait_until".into(), 2, false)];
    let mut ignoring = Vec::new();
    let mut unknown = Vec::new();
    let mut checked = 0;
    while checked < waits.len() {
        let (callee, index, method_self) = waits[checked].clone();
        checked += 1;
        for (file, scanned) in files.iter().enumerate() {
            let tokens = &scanned.tokens;
            for i in 1..tokens.len().saturating_sub(1) {
                if tokens[i] != callee || tokens[i + 1] != "(" || tokens[i - 1] == "fn" {
                    continue;
                }
                let as_method = tokens[i - 1] == ".";
                // `Headless::wait_until` is a method of three arguments;
                // other types' `wait_until`s take more.
                let args = call_arguments(tokens, i + 1);
                let index = if as_method && method_self {
                    index - 1
                } else {
                    index
                };
                if callee == "wait_until" && (!as_method || args.len() != 3) {
                    continue;
                }
                let Some(&span) = args.get(index) else {
                    continue;
                };
                let line = format!("tests/app/{}: {callee}(…) predicate", scanned.name);
                match predicate(files, file, span) {
                    Predicate::Reads => {}
                    Predicate::Ignores => ignoring.push(line),
                    Predicate::Unknown => unknown.push(line),
                    Predicate::Forwards(param) => {
                        let item = scanned.enclosing(span.0).unwrap();
                        let wait = (
                            item.name.to_owned(),
                            param,
                            item.params.first() == Some(&"self"),
                        );
                        if !waits.contains(&wait) {
                            waits.push(wait);
                        }
                    }
                }
            }
        }
    }
    (ignoring, unknown)
}

/// `Headless::wait_until` only re-evaluates its predicate when the UI emits a
/// batch; waiting on external state (fakes, store, native host) with an unused
/// `Screen` parameter hangs on an idle screen. Use `Headless::wait_outside`.
///
/// Closures and named predicates are both followed ([`screen_ignoring_waits`]);
/// a predicate the scan cannot resolve fails too, so a new form cannot hide
/// one that ignores the screen.
#[test]
fn wait_until_never_ignores_screen() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/app");
    let mut paths = Vec::new();
    sources(&root, &mut paths);
    paths.sort();
    let texts: Vec<(String, String)> = paths
        .iter()
        .map(|path| {
            (
                file_name(&root, path),
                std::fs::read_to_string(path).unwrap(),
            )
        })
        .filter(|(name, _)| name != "headless.rs" && name != "architecture.rs")
        .collect();
    let files: Vec<Scanned<'_>> = texts
        .iter()
        .map(|(name, text)| Scanned::new(name.clone(), text))
        .collect();
    let (ignoring, unknown) = screen_ignoring_waits(&files);
    assert!(
        ignoring.is_empty(),
        "`wait_until` predicates ignoring `Screen`; use `wait_outside` for non-UI state:\n{}",
        ignoring.join("\n")
    );
    assert!(
        unknown.is_empty(),
        "`wait_until` predicates the ratchet cannot follow; pass a closure, a `let` \
         closure, or a `fn` taking the screen:\n{}",
        unknown.join("\n")
    );
}

fn screen_ignoring(source: &str) -> (usize, usize) {
    let files = [Scanned::new("case.rs".into(), source)];
    let (ignoring, unknown) = screen_ignoring_waits(&files);
    (ignoring.len(), unknown.len())
}

#[test]
fn unused_screen_wait_until_detector_catches_external_polls() {
    let source = "
        app.wait_until(\"screen\", WAIT, |s| s.matches(\"id:ok\").unwrap());
        app.wait_until(\"fake\", Duration::from_secs(5), |_| ready());
        fixture.app.wait_until(\"moved\", WAIT, move |_screen| flag.load());
        app.wait_outside(\"ok\", WAIT, || ready());
    ";
    assert_eq!(screen_ignoring(source), (2, 0));
}

#[test]
fn unused_screen_wait_until_detector_handles_named_and_underscore_usage() {
    let source = "
        app.wait_until(\"used underscore\", WAIT, |_screen| _screen.shows(\"ok\"));
        app.wait_until(\"unused named\", WAIT, |screen| ready());
        app.wait_until(\"field access only\", WAIT, |screen| other.screen());
    ";
    assert_eq!(screen_ignoring(source), (2, 0));
}

#[test]
fn unused_screen_wait_until_detector_handles_typed_parameters() {
    let source = "
        app.wait_until(\"typed used\", WAIT, |screen: &Screen| screen.shows(\"ok\"));
        app.wait_until(\"typed unused\", WAIT, |screen: &nsh_testing::Screen| ready());
        app.wait_until(\"typed wildcard\", WAIT, |_: &Screen| ready());
    ";
    assert_eq!(screen_ignoring(source), (2, 0));
}

#[test]
fn unused_screen_wait_until_detector_handles_comments_and_url_strings() {
    let source = r#"
        app.wait_until("http://example.test/a", WAIT, |screen| ready());
        // app.wait_until("commented out", WAIT, |_| ready());
        /* app.wait_until("block /* nested */ comment", WAIT, |_| ready()); */
        app.wait_until("with inline comment", /* ignore */ WAIT, |s /* : &Screen */| s.shows("ok"));
    "#;
    assert_eq!(screen_ignoring(source), (1, 0));
}

#[test]
fn unused_screen_wait_until_detector_follows_named_predicates() {
    // `personalization::loaded_stream` before it waited with `wait_outside`.
    let source = r#"
        pub fn loaded_stream(app: &mut Headless, opened: &Opened, url: &str) {
            let authorized = |_: &nsh_testing::Screen| {
                opened.lock().unwrap().last().is_some_and(|last| last == url)
            };
            step(app.wait_until("authorized synthetic stream", TIMEOUT, authorized));
        }
    "#;
    assert_eq!(screen_ignoring(source), (1, 0));
    let source = r#"
        fn visible(screen: &Screen) -> bool { screen.shows("ok") }
        fn idle(_screen: &Screen) -> bool { ready() }
        fn shown(open: bool) -> impl Fn(&Screen) -> bool { move |s| s.shows("x") == open }
        fn stored(at: usize) -> impl Fn(&Screen) -> bool {
            let rows = all().iter().filter(|r| r.ok).count();
            move |_| rows > at
        }
        fn case(app: &mut Headless) {
            let open = |open: bool| move |s: &Screen| s.shows("y") == open;
            let gone = |_: usize| move |_s: &Screen| ready();
            app.wait_until("a", WAIT, visible);
            app.wait_until("b", WAIT, crate::here::idle);
            app.wait_until("c", WAIT, shown(true));
            app.wait_until("d", WAIT, stored(1));
            app.wait_until("e", WAIT, open(true));
            app.wait_until("f", WAIT, gone(2));
        }
    "#;
    assert_eq!(screen_ignoring(source), (3, 0));
}

#[test]
fn unused_screen_wait_until_detector_follows_helpers_and_reports_unknown_forms() {
    let source = r#"
        fn helper(app: &mut Headless, done: impl Fn(&Screen) -> bool) {
            step(app.wait_until("helper", WAIT, done));
        }
        impl Rig {
            fn wait(&mut self, what: &str, done: impl Fn(&Screen) -> bool) {
                step(self.app.wait_until(what, WAIT, done));
            }
        }
        fn case(app: &mut Headless, rig: &mut Rig) {
            helper(app, |_| ready());
            helper(app, |s| s.shows("ok"));
            rig.wait("fake", |_| ready());
            rig.wait("screen", |s| s.shows("ok"));
            app.wait_until("kept", WAIT, predicates[0]);
            for visible in [true] { app.wait_until("pattern", WAIT, visible); }
            player.wait_until(app, &server, "another type's", |_| ready());
        }
    "#;
    assert_eq!(screen_ignoring(source), (2, 2));
}

/// Shrink-only cap on `wait_outside_advancing` call sites across `tests/app/`.
/// Prefer advancing a known timer explicitly and waiting with `wait_outside`
/// (which holds manual app clocks fixed).
const WAIT_OUTSIDE_ADVANCING_LIMIT: usize = 13;

fn count_method_calls(source: &str, method: &str) -> usize {
    let tokens = rust_tokens(source);
    let mut count = 0usize;
    let mut i = 0usize;
    while i + 2 < tokens.len() {
        if tokens[i] == "." && tokens[i + 1] == method && tokens[i + 2] == "(" {
            count += 1;
        }
        i += 1;
    }
    count
}

#[test]
fn wait_outside_advancing_count_only_shrinks() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/app");
    let mut files = Vec::new();
    sources(&root, &mut files);
    files.sort();
    let mut total = 0usize;
    for file in files {
        let name = file_name(&root, &file);
        if matches!(
            name.as_str(),
            "headless.rs" | "isolated.rs" | "architecture.rs"
        ) {
            continue;
        }
        let source = std::fs::read_to_string(&file).unwrap();
        total += count_method_calls(&source, "wait_outside_advancing");
    }
    assert_eq!(
        total, WAIT_OUTSIDE_ADVANCING_LIMIT,
        "tests/app has {total} `wait_outside_advancing` call(s); expected \
         {WAIT_OUTSIDE_ADVANCING_LIMIT} (use `wait_outside` or lower the limit)"
    );
}

/// Shrink-only cap on `thread::sleep` calls across `tests/app/` (excluding
/// harness internals `isolated.rs` and `support.rs`). Prefer deterministic
/// waits (`wait_outside`, `wait_for*`, manual-clock `run_for`) or latches.
const TEST_THREAD_SLEEP_LIMIT: usize = 26;

fn count_thread_sleeps(source: &str) -> usize {
    let tokens = rust_tokens(source);
    let mut count = 0usize;
    let mut i = 0usize;
    while i + 1 < tokens.len() {
        if tokens[i] == "sleep" && tokens[i + 1] == "(" && (i == 0 || tokens[i - 1] != ".") {
            count += 1;
        }
        i += 1;
    }
    count
}

#[test]
fn test_thread_sleep_count_only_shrinks() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/app");
    let mut files = Vec::new();
    sources(&root, &mut files);
    files.sort();
    let mut total = 0usize;
    for file in files {
        let name = file_name(&root, &file);
        if matches!(
            name.as_str(),
            "isolated.rs" | "support.rs" | "architecture.rs"
        ) {
            continue;
        }
        let source = std::fs::read_to_string(&file).unwrap();
        total += count_thread_sleeps(&source);
    }
    assert_eq!(
        total, TEST_THREAD_SLEEP_LIMIT,
        "tests/app has {total} `thread::sleep` call(s); expected \
         {TEST_THREAD_SLEEP_LIMIT} (use `wait_outside`/`run_for` or lower the limit)"
    );
}

/// Loops in `tests/app/` that move the app clock until something holds:
/// each pass runs `run_for`/`fast_forward`, and the loop ends on a
/// condition (`while` testing a call or a negation, or a `break`/`return`
/// in its body). On a manual clock such a wait moves app time as fast as the
/// loop spins, so every app timer (toasts, the play bar's auto-hide,
/// refresh scheduling) fires mid-scenario. Wait with `wait_outside` (the
/// clock fixed) and advance a known timer explicitly instead.
///
/// Shrink-only; the two left are `rate_match`'s waits for the player's
/// source token. Loops that move the clock a fixed number of times
/// (`for _ in 0..3 { run_for(…) }`, `while held < ms`) are not counted:
/// they pass a known amount of time rather than wait.
const CLOCK_MOVING_WAIT_LOOP_LIMIT: usize = 2;

/// The `while`/`loop`/`for` loops in `source` that wait by moving the clock
/// ([`CLOCK_MOVING_WAIT_LOOP_LIMIT`]).
fn clock_moving_wait_loops(source: &str) -> usize {
    let tokens = rust_tokens(source);
    let mut count = 0usize;
    for (i, &token) in tokens.iter().enumerate() {
        if !matches!(token, "while" | "loop" | "for") || (i > 0 && tokens[i - 1] == ".") {
            continue;
        }
        // The body: the first `{` at the loop's own depth.
        let mut open = i + 1;
        let mut depth = 0usize;
        while open < tokens.len() {
            match tokens[open] {
                "{" if depth == 0 => break,
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" => depth = depth.saturating_sub(1),
                ";" if depth == 0 => break,
                _ => {}
            }
            open += 1;
        }
        if tokens.get(open) != Some(&"{") {
            continue;
        }
        let head = &tokens[i + 1..open];
        let body = &tokens[open + 1..group_end(&tokens, open)];
        let moves_clock = body.windows(3).any(|window| {
            window[0] == "." && matches!(window[1], "run_for" | "fast_forward") && window[2] == "("
        });
        let conditional = match token {
            "while" => head.contains(&"(") || head.contains(&"!"),
            _ => false,
        } || body.contains(&"break")
            || body.contains(&"return");
        if moves_clock && conditional {
            count += 1;
        }
    }
    count
}

#[test]
fn clock_moving_wait_loops_only_shrink() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/app");
    let mut files = Vec::new();
    sources(&root, &mut files);
    files.sort();
    let mut found = Vec::new();
    for file in files {
        let name = file_name(&root, &file);
        if matches!(
            name.as_str(),
            "headless.rs" | "isolated.rs" | "architecture.rs"
        ) {
            continue;
        }
        let count = clock_moving_wait_loops(&std::fs::read_to_string(&file).unwrap());
        if count > 0 {
            found.push(format!("tests/app/{name}: {count}"));
        }
    }
    let total: usize = found
        .iter()
        .map(|line| line.rsplit(' ').next().unwrap().parse::<usize>().unwrap())
        .sum();
    assert_eq!(
        total,
        CLOCK_MOVING_WAIT_LOOP_LIMIT,
        "tests/app has {total} loop(s) that wait by moving the app clock; expected \
         {CLOCK_MOVING_WAIT_LOOP_LIMIT} (wait with `wait_outside`, advance known timers \
         explicitly, or lower the limit):\n{}",
        found.join("\n")
    );
}

#[test]
fn clock_moving_wait_loop_detector_catches_waits_not_fixed_passes() {
    let source = "
        fn until(app: &mut Headless, done: impl Fn(&Headless) -> bool) {
            while !done(app) {
                step(app.run_for(Duration::from_millis(100)));
            }
        }
        fn token(&mut self) -> u64 {
            for _ in 0..100 {
                if let Some(token) = self.token() { return token; }
                step(self.app.run_for(Duration::from_millis(100)));
            }
            panic!();
        }
        fn hold(app: &mut Headless) {
            loop {
                step(app.fast_forward(Duration::from_secs(1)));
                if ready() { break; }
            }
        }
        fn passes(app: &mut Headless) {
            for _ in 0..3 { step(app.run_for(Duration::from_millis(50))); }
            let mut held = 0;
            while held < 500 { step(app.run_for(Duration::from_millis(50))); held += 50; }
            while !ready() { step(app.wait_outside(\"ready\", WAIT, || ready())); }
        }
    ";
    assert_eq!(clock_moving_wait_loops(source), 3);
}

fn imported_nsh_headless_names(tokens: &[&str]) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut type_names = BTreeSet::new();
    let mut crate_aliases = BTreeSet::from(["nsh_testing".to_owned()]);
    let mut i = 0usize;
    while i < tokens.len() {
        if tokens[i] != "use" {
            i += 1;
            continue;
        }
        let start = i + 1;
        let mut end = start;
        while end < tokens.len() && tokens[end] != ";" {
            end += 1;
        }
        let mut stmt = &tokens[start..end];
        if stmt.first() == Some(&"::") {
            stmt = &stmt[1..];
        }
        if stmt.first() == Some(&"nsh_testing") {
            if stmt.get(1) == Some(&"as")
                && let Some(&alias) = stmt.get(2)
            {
                crate_aliases.insert(alias.to_owned());
            } else if stmt.get(1) == Some(&"::") {
                let mut j = 2usize;
                while j < stmt.len() {
                    if stmt[j] == "*" {
                        type_names.insert("Headless".to_owned());
                    } else if stmt[j] == "Headless" {
                        if stmt.get(j + 1) == Some(&"as")
                            && let Some(&alias) = stmt.get(j + 2)
                        {
                            type_names.insert(alias.to_owned());
                            j += 3;
                            continue;
                        }
                        type_names.insert("Headless".to_owned());
                    }
                    j += 1;
                }
            }
        }
        i = end + 1;
    }
    (type_names, crate_aliases)
}

fn direct_nsh_headless_starts(source: &str) -> usize {
    let tokens = rust_tokens(source);
    let (imported, crate_aliases) = imported_nsh_headless_names(&tokens);
    let mut count = 0usize;
    let mut i = 0usize;
    while i < tokens.len() {
        if i + 5 < tokens.len()
            && crate_aliases.contains(tokens[i])
            && tokens[i + 1] == "::"
            && tokens[i + 2] == "Headless"
            && tokens[i + 3] == "::"
            && tokens[i + 4].starts_with("start")
            && tokens[i + 5] == "("
        {
            count += 1;
            i += 6;
            continue;
        }
        if i + 3 < tokens.len()
            && (i == 0 || tokens[i - 1] != "::")
            && imported.contains(tokens[i])
            && tokens[i + 1] == "::"
            && tokens[i + 2].starts_with("start")
            && tokens[i + 3] == "("
        {
            count += 1;
            i += 4;
            continue;
        }
        i += 1;
    }
    count
}

/// Every app scenario must start `Headless` through `crate::headless::Headless`
/// so `IPTV_TEST_WAIT_SCALE`, late-pick handling, and wait failure diagnostics
/// are never bypassed.
#[test]
fn app_tests_start_headless_through_wrapper() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/app");
    let mut files = Vec::new();
    sources(&root, &mut files);
    files.sort();
    for file in files {
        let name = file_name(&root, &file);
        if name == "headless.rs" || name == "architecture.rs" {
            continue;
        }
        let source = std::fs::read_to_string(&file).unwrap();
        let hits = direct_nsh_headless_starts(&source);
        assert_eq!(
            hits, 0,
            "tests/app/{name} starts `nsh_testing::Headless` directly ({hits} call(s)); use `crate::headless::Headless`"
        );
    }
}

fn standard_clock_reads(source: &str) -> Vec<String> {
    let stripped = shipped(source);
    let tokens = rust_tokens(&stripped);
    tokens
        .into_iter()
        .filter(|tok| matches!(*tok, "Instant" | "SystemTime"))
        .map(str::to_owned)
        .collect()
}

#[test]
fn stability_ratchet_detectors_handle_comments_and_paths() {
    let source = r#"
        // std::thread::sleep(Duration::from_secs(1));
        std::thread::sleep(Duration::from_millis(5));
        thread::sleep(Duration::from_millis(5));
        app.wait_outside_advancing("timer", WAIT, || true);
        // nsh_testing::Headless::start(cfg);
        use nsh_testing::Headless;
        use nsh_testing::{Headless as RawHeadless};
        nsh_testing::Headless::start(cfg);
        nsh_testing::Headless::start_with_link(cfg, "url");
        Headless::start(cfg);
        RawHeadless::start_with_text_engine(cfg, f);
        crate::headless::Headless::start(cfg);
    "#;
    assert_eq!(count_thread_sleeps(source), 2);
    assert_eq!(count_method_calls(source, "wait_outside_advancing"), 1);
    assert_eq!(direct_nsh_headless_starts(source), 4);

    let nav_source = r#"
        let url = "https://example.test/Instant::now()";
        let _ = Instant::now();
    "#;
    assert_eq!(standard_clock_reads(nav_source), vec!["Instant"]);
}

/// `iptv-nav` classifies taps vs holds from explicit `SourceTime` and caller-
/// supplied monotonic timestamps; reading OS clocks there would reintroduce
/// handler-latency skew (#457).
#[test]
fn nav_crate_never_reads_standard_clocks() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("iptv-nav/src");
    let mut files = Vec::new();
    sources(&root, &mut files);
    files.sort();
    for file in files {
        let name = file_name(&root, &file);
        let source = std::fs::read_to_string(&file).unwrap();
        let reads = standard_clock_reads(&source);
        assert!(
            reads.is_empty(),
            "iptv-nav/src/{name} references OS clock type `{}`; pass explicit SourceTime/monotonic timestamps instead (#457)",
            reads[0]
        );
    }
}

/// A feature converted to the store pattern (`stores/` + pages) stays at zero
/// on all boundary checks and never leaves this list.
struct ConvertedStore {
    name: &'static str,
    store_files: &'static [&'static str],
    page_files: &'static [&'static str],
    port_files: &'static [&'static str],
}

/// Maximum public functions on a converted store before it requires a
/// shrink-only exact-match exception in `CONVERTED_STORE_PUBLIC_FN_EXCEPTIONS`.
const STORE_PUBLIC_FN_BUDGET: usize = 35;

/// Shrink-only exact-match exceptions for converted stores currently over
/// `STORE_PUBLIC_FN_BUDGET`. Counts may only go down; remove an entry once
/// the store is at or below `STORE_PUBLIC_FN_BUDGET`.
const CONVERTED_STORE_PUBLIC_FN_EXCEPTIONS: &[(&str, usize)] = &[
    ("cast", 48),
    ("chrome", 38),
    ("guide", 72),
    ("multiview", 54),
    ("parental", 43),
    ("player", 40),
    ("recordings", 40),
    ("settings", 36),
    ("shared", 43),
    ("vod", 49),
];

/// Valid owner labels for `CONVERTED_STORE_NEEDS` so typos like `"playbak"`
/// fail immediately. Add a new feature/store or `root::*` owner here when a
/// store introduces a legitimate need ending at it.
const KNOWN_NEED_OWNERS: &[&str] = &[
    "backup",
    "cast",
    "custom_groups",
    "epg_sources",
    "favorites_editor",
    "guide",
    "guide_assign",
    "guide_inspect",
    "guide_repair",
    "media",
    "menu",
    "organization",
    "panels",
    "parental",
    "playback",
    "playlists",
    "recordings",
    "remote_editor",
    "root::live_tune",
    "search",
    "settings",
    "shared",
    "shell",
    "updates",
    "wizard",
];

/// Checked-in `(store_name, need, owner)` inventory of everything each converted
/// store needs from another owner (every `*Hooks` field, raw closure constructor
/// argument, and `root::*` call). Moving a need to a different route keeps its
/// line under the same owner; a line leaves only when the store stops needing it.
/// Kept strictly sorted by `(store_name, need)` so parallel lanes do not collide.
const CONVERTED_STORE_NEEDS: &[(&str, &str, &str)] = &[
    ("backup", "BackupHooks::on_settings_changed", "shared"),
    ("backup", "BackupHooks::request_settings_access", "parental"),
    ("cast", "CastHooks::can_cast_playback", "playback"),
    ("cast", "CastHooks::chooser::Close", "shell"),
    ("cast", "CastHooks::chooser::CloseIfCastOrAirPlay", "shell"),
    ("cast", "CastHooks::chooser::CloseIfCastOrEnded", "shell"),
    ("cast", "CastHooks::chooser::OpenAirPlay", "shell"),
    ("cast", "CastHooks::chooser::OpenCastEnded", "shell"),
    ("cast", "CastHooks::chooser::ShowReceivers", "shell"),
    ("cast", "CastHooks::handoff_end", "playback"),
    ("cast", "CastHooks::handoff_remote_active", "playback"),
    ("cast", "CastHooks::handoff_set_paused", "playback"),
    ("cast", "CastHooks::handoff_stop_local", "playback"),
    ("cast", "CastHooks::is_cast_chooser_open", "shell"),
    ("cast", "CastHooks::is_paused", "playback"),
    ("cast", "CastHooks::live_target", "root::live_tune"),
    ("cast", "CastHooks::main_channel_key", "playback"),
    ("cast", "CastHooks::playing_channel", "playback"),
    (
        "channels_list",
        "ChannelsListHooks::has_group_options",
        "menu",
    ),
    (
        "channels_list",
        "ChannelsListHooks::hide_panels",
        "playback",
    ),
    (
        "channels_list",
        "ChannelsListHooks::is_accessibility_hidden",
        "shell",
    ),
    ("channels_list", "ChannelsListHooks::is_fullscreen", "shell"),
    (
        "channels_list",
        "ChannelsListHooks::is_picking_multiview",
        "playback",
    ),
    ("channels_list", "ChannelsListHooks::on_drag", "playback"),
    (
        "channels_list",
        "ChannelsListHooks::on_list_closed",
        "playback",
    ),
    (
        "channels_list",
        "ChannelsListHooks::on_multiview_picked",
        "playback",
    ),
    (
        "channels_list",
        "ChannelsListHooks::open_channel_menu",
        "menu",
    ),
    (
        "channels_list",
        "ChannelsListHooks::open_group_options",
        "menu",
    ),
    ("channels_list", "ChannelsListHooks::pick_from", "playback"),
    (
        "channels_list",
        "ChannelsListHooks::play_channel",
        "playback",
    ),
    (
        "channels_list",
        "ChannelsListHooks::playing_channel",
        "playback",
    ),
    ("channels_list", "ChannelsListHooks::preview_group", "guide"),
    (
        "channels_list",
        "ChannelsListHooks::toggle_pause",
        "playback",
    ),
    ("channels_list", "ChannelsListHooks::zap", "playback"),
    ("chooser", "ChooserHooks::audible_volume", "media"),
    ("chooser", "ChooserHooks::audio_delay_ms", "media"),
    ("chooser", "ChooserHooks::cast_action::PlayHere", "cast"),
    ("chooser", "ChooserHooks::cast_action::Select", "cast"),
    (
        "chooser",
        "ChooserHooks::cast_state::DestinationSelected",
        "cast",
    ),
    ("chooser", "ChooserHooks::cast_state::IsBusy", "cast"),
    ("chooser", "ChooserHooks::channel_number", "guide"),
    ("chooser", "ChooserHooks::choose_track", "playback"),
    ("chooser", "ChooserHooks::guide_now", "guide"),
    ("chooser", "ChooserHooks::main_stream_key", "playback"),
    ("chooser", "ChooserHooks::picture_size", "shared"),
    ("chooser", "ChooserHooks::play_bar_activate", "playback"),
    ("chooser", "ChooserHooks::play_bar_label", "playback"),
    ("chooser", "ChooserHooks::play_bar_overflow", "playback"),
    ("chooser", "ChooserHooks::play_recent", "playback"),
    ("chooser", "ChooserHooks::playing_channel", "playback"),
    ("chooser", "ChooserHooks::resume_after_cast", "playback"),
    ("chooser", "ChooserHooks::set_audio_delay_ms", "media"),
    ("chooser", "ChooserHooks::set_picture_size", "shared"),
    ("chooser", "ChooserHooks::set_sleep", "media"),
    ("chooser", "ChooserHooks::set_volume", "media"),
    ("chooser", "ChooserHooks::sleep_minutes", "media"),
    ("chooser", "ChooserHooks::stream_key", "playback"),
    ("chooser", "ChooserHooks::touch_zap", "playback"),
    ("chooser", "ChooserHooks::tracks", "playback"),
    (
        "custom_groups",
        "CustomGroupsHooks::open_reorder",
        "organization",
    ),
    (
        "custom_groups",
        "CustomGroupsHooks::protected_settings",
        "parental",
    ),
    (
        "epg_sources",
        "EpgSourcesHooks::open_inspect",
        "guide_inspect",
    ),
    (
        "epg_sources",
        "EpgSourcesHooks::protected_settings_if",
        "parental",
    ),
    (
        "epg_sources",
        "EpgSourcesHooks::retire_parental_gate",
        "parental",
    ),
    (
        "epg_sources",
        "EpgSourcesHooks::settings_is_open",
        "settings",
    ),
    (
        "favorites_editor",
        "FavoritesEditorHooks::current_guide_list",
        "guide",
    ),
    (
        "favorites_editor",
        "FavoritesEditorHooks::with_favorites",
        "shared",
    ),
    (
        "guide_inspect",
        "GuideInspectHooks::add_repair",
        "guide_repair",
    ),
    (
        "guide_inspect",
        "GuideInspectHooks::open_repair_history",
        "guide_repair",
    ),
    (
        "guide_inspect",
        "GuideInspectHooks::reopen_repair",
        "guide_repair",
    ),
    (
        "guide_repair",
        "GuideRepairHooks::dismiss_inspection_input",
        "guide_inspect",
    ),
    (
        "guide_repair",
        "GuideRepairHooks::inspection_cancel_token",
        "guide_inspect",
    ),
    (
        "guide_repair",
        "GuideRepairHooks::protected_settings",
        "parental",
    ),
    ("media", "MediaHooks::cast_volume", "cast"),
    ("media", "MediaHooks::listen_to_main", "playback"),
    ("media", "MediaHooks::other_window_audible", "playback"),
    ("media", "MediaHooks::stop_playback", "playback"),
    ("menu", "MenuHooks::allow_guide_channel", "playback"),
    ("menu", "MenuHooks::can_open_player_window", "playback"),
    ("menu", "MenuHooks::clock_text", "guide"),
    ("menu", "MenuHooks::guide_contains_channel", "guide"),
    ("menu", "MenuHooks::guide_context", "guide"),
    ("menu", "MenuHooks::guide_offset", "playback"),
    ("menu", "MenuHooks::guide_tap", "guide"),
    ("menu", "MenuHooks::hold_browse_playback", "playback"),
    ("menu", "MenuHooks::is_favorite", "shared"),
    ("menu", "MenuHooks::live_target", "root::live_tune"),
    ("menu", "MenuHooks::missing_favorites_banner", "guide"),
    ("menu", "MenuHooks::missing_favorites_confirm", "guide"),
    ("menu", "MenuHooks::missing_favorites_dismiss", "guide"),
    ("menu", "MenuHooks::now_minute", "guide"),
    ("menu", "MenuHooks::open_custom_group_copy", "custom_groups"),
    (
        "menu",
        "MenuHooks::open_custom_group_create",
        "custom_groups",
    ),
    (
        "menu",
        "MenuHooks::open_favorites_editor",
        "favorites_editor",
    ),
    ("menu", "MenuHooks::open_guide_assign", "guide_assign"),
    ("menu", "MenuHooks::open_player_window", "playback"),
    (
        "menu",
        "MenuHooks::open_playlist_guide_actions",
        "playlists",
    ),
    ("menu", "MenuHooks::open_search", "search"),
    ("menu", "MenuHooks::open_settings", "settings"),
    (
        "menu",
        "MenuHooks::organization_action::OpenContextReorder",
        "organization",
    ),
    (
        "menu",
        "MenuHooks::organization_action::OpenGroupReorder",
        "organization",
    ),
    (
        "menu",
        "MenuHooks::organization_action::OpenGroups",
        "organization",
    ),
    (
        "menu",
        "MenuHooks::organization_action::OpenMode",
        "organization",
    ),
    (
        "menu",
        "MenuHooks::organization_action::OpenPlaylistReorder",
        "organization",
    ),
    (
        "menu",
        "MenuHooks::organization_action::OpenSort",
        "organization",
    ),
    (
        "menu",
        "MenuHooks::organization_action::RenameGroup",
        "organization",
    ),
    (
        "menu",
        "MenuHooks::organization_action::SetBlock",
        "organization",
    ),
    ("menu", "MenuHooks::parental_block", "parental"),
    ("menu", "MenuHooks::parental_manage", "parental"),
    ("menu", "MenuHooks::playback_context", "playback"),
    ("menu", "MenuHooks::program_description", "guide"),
    (
        "menu",
        "MenuHooks::recording_action::PerformChannel",
        "recordings",
    ),
    (
        "menu",
        "MenuHooks::recording_action::RecordDetails",
        "recordings",
    ),
    (
        "menu",
        "MenuHooks::recording_action::RecordOrigin",
        "recordings",
    ),
    (
        "menu",
        "MenuHooks::recording_action::Remember",
        "recordings",
    ),
    ("menu", "MenuHooks::recording_channel_action", "recordings"),
    (
        "menu",
        "MenuHooks::recording_details_can_record",
        "recordings",
    ),
    ("menu", "MenuHooks::select_archive", "playback"),
    ("menu", "MenuHooks::settings_guarded", "parental"),
    ("menu", "MenuHooks::shown_source", "shared"),
    ("organization", "OrganizationHooks::entry_name", "guide"),
    (
        "organization",
        "OrganizationHooks::guide_order_keys",
        "guide",
    ),
    ("organization", "OrganizationHooks::is_top_overlay", "shell"),
    (
        "organization",
        "OrganizationHooks::open_groups_on_close",
        "guide",
    ),
    (
        "organization",
        "OrganizationHooks::prepare_context_reorder",
        "shared",
    ),
    (
        "organization",
        "OrganizationHooks::prepare_group_reorder",
        "shared",
    ),
    (
        "organization",
        "OrganizationHooks::prepare_playlist_reorder",
        "shared",
    ),
    (
        "organization",
        "OrganizationHooks::reorder_favorite",
        "guide",
    ),
    (
        "organization",
        "OrganizationHooks::reorder_placement",
        "guide",
    ),
    (
        "organization",
        "OrganizationHooks::settings_guarded",
        "parental",
    ),
    ("parental", "ParentalHooks::on_abort", "playback"),
    (
        "parental",
        "ParentalHooks::on_policy_changed",
        "root::live_tune",
    ),
    ("parental", "ParentalHooks::on_settings_changed", "shared"),
    ("playlists", "PlaylistsHooks::open_add_wizard", "wizard"),
    (
        "playlists",
        "PlaylistsHooks::open_custom_groups",
        "custom_groups",
    ),
    (
        "playlists",
        "PlaylistsHooks::open_epg_sources",
        "epg_sources",
    ),
    (
        "playlists",
        "PlaylistsHooks::open_organization::Organize",
        "organization",
    ),
    (
        "playlists",
        "PlaylistsHooks::open_organization::ReorderGroups",
        "organization",
    ),
    (
        "playlists",
        "PlaylistsHooks::open_organization::ReorderPlaylists",
        "organization",
    ),
    (
        "playlists",
        "PlaylistsHooks::open_organization::SortGroups",
        "organization",
    ),
    ("playlists", "PlaylistsHooks::open_playlist_order", "shell"),
    ("playlists", "PlaylistsHooks::picks_files", "backup"),
    (
        "playlists",
        "PlaylistsHooks::request_settings_access",
        "parental",
    ),
    ("playlists", "PlaylistsHooks::return_to_browse", "shell"),
    ("playlists", "PlaylistsHooks::settings_guarded", "parental"),
    ("playlists", "PlaylistsHooks::wizard_is_open", "wizard"),
    ("recordings", "RecordingsHooks::close_description", "shell"),
    ("recordings", "RecordingsHooks::flush_on_demand", "playback"),
    (
        "recordings",
        "RecordingsHooks::focused_guide_origin",
        "guide",
    ),
    ("recordings", "RecordingsHooks::is_fullscreen", "shell"),
    ("recordings", "RecordingsHooks::now_minute", "guide"),
    ("recordings", "RecordingsHooks::play_recording", "playback"),
    (
        "recordings",
        "RecordingsHooks::playing_live_channel",
        "playback",
    ),
    (
        "recordings",
        "RecordingsHooks::playing_recorded",
        "playback",
    ),
    (
        "recordings",
        "RecordingsHooks::request_parental",
        "parental",
    ),
    (
        "recordings",
        "RecordingsHooks::return_to_player",
        "playback",
    ),
    ("recordings", "RecordingsHooks::stop_playback", "playback"),
    ("search", "SearchHooks::data_version", "shared"),
    ("search", "SearchHooks::favorites", "shared"),
    ("search", "SearchHooks::multiview_list_closed", "playback"),
    ("search", "SearchHooks::multiview_picked", "playback"),
    ("search", "SearchHooks::now_minute", "guide"),
    ("search", "SearchHooks::open_description", "shell"),
    ("search", "SearchHooks::playing_channel", "playback"),
    ("search", "SearchHooks::return_to_browse", "shell"),
    ("search", "SearchHooks::show_history", "shared"),
    ("search", "SearchHooks::watch", "playback"),
    ("settings", "SettingsHooks::airplay_ports", "cast"),
    (
        "settings",
        "SettingsHooks::backup_command::Export",
        "backup",
    ),
    (
        "settings",
        "SettingsHooks::backup_command::ProbePickers",
        "backup",
    ),
    (
        "settings",
        "SettingsHooks::backup_command::RequestRestore",
        "backup",
    ),
    ("settings", "SettingsHooks::backup_create_picker", "backup"),
    ("settings", "SettingsHooks::change_pin", "parental"),
    ("settings", "SettingsHooks::clear_search_history", "search"),
    ("settings", "SettingsHooks::format_timestamp", "guide"),
    (
        "settings",
        "SettingsHooks::open_remote_editor",
        "remote_editor",
    ),
    ("settings", "SettingsHooks::open_updates", "updates"),
    ("settings", "SettingsHooks::pacing_so_far", "playback"),
    ("settings", "SettingsHooks::playlist_action::Add", "wizard"),
    (
        "settings",
        "SettingsHooks::playlist_action::Delete",
        "playlists",
    ),
    (
        "settings",
        "SettingsHooks::playlist_action::GuideSources",
        "epg_sources",
    ),
    (
        "settings",
        "SettingsHooks::playlist_action::Manage",
        "playlists",
    ),
    (
        "settings",
        "SettingsHooks::playlist_action::Options",
        "playlists",
    ),
    (
        "settings",
        "SettingsHooks::playlist_action::Reorder",
        "organization",
    ),
    ("settings", "SettingsHooks::playlist_summary", "playlists"),
    (
        "settings",
        "SettingsHooks::playlists_task_hint",
        "playlists",
    ),
    ("settings", "SettingsHooks::protected_settings", "parental"),
    (
        "settings",
        "SettingsHooks::request_parental_settings",
        "parental",
    ),
    ("settings", "SettingsHooks::reset_watch_history", "playback"),
    ("settings", "SettingsHooks::settings_guarded", "parental"),
    ("settings", "SettingsHooks::show_airplay_setup", "cast"),
    ("updates", "UpdatesHooks::back_controls", "shell"),
    ("updates", "UpdatesHooks::close_after_shutdown", "playback"),
    ("updates", "UpdatesHooks::flush_bookmarks", "playback"),
    ("updates", "UpdatesHooks::format_timestamp", "guide"),
    ("updates", "UpdatesHooks::no_other_overlay_open", "shell"),
    ("updates", "UpdatesHooks::settings_guarded", "parental"),
    (
        "updates",
        "UpdatesHooks::top_overlay_is_app_update",
        "shell",
    ),
    ("vod", "VodHooks::block_parental", "parental"),
    ("vod", "VodHooks::enforce_parental", "parental"),
    ("vod", "VodHooks::navigation_offered", "shared"),
    ("vod", "VodHooks::open_add_playlist", "wizard"),
    ("vod", "VodHooks::open_playlist_on_demand", "playlists"),
    ("vod", "VodHooks::open_recordings", "recordings"),
    ("vod", "VodHooks::play_vod", "playback"),
    ("vod", "VodHooks::request_parental", "parental"),
    ("vod", "VodHooks::source_vods", "shared"),
    ("vod", "VodHooks::stop_playback", "playback"),
    ("vod", "VodHooks::vod_playing_ended_is", "playback"),
    ("vod", "VodHooks::vod_playing_item_is", "playback"),
    ("vod", "VodHooks::vod_playing_key_is", "playback"),
    ("vod", "VodHooks::vod_playing_none", "playback"),
    ("vod", "VodHooks::where_watched", "playback"),
    ("wizard", "WizardHooks::ask_before_leaving", "shell"),
    ("wizard", "WizardHooks::on_playlist_added", "shared"),
    ("wizard", "WizardHooks::request_restore", "backup"),
    ("wizard", "WizardHooks::request_settings_access", "parental"),
    ("wizard", "WizardHooks::restore_availability", "backup"),
];

/// Exact-match `(root_file, public_fn_count, ui_param_fn_count, forwarder_fn_count)` budget for
/// every coordinator file under `src/root/`. Strictly sorted by file path.
/// `forwarder_fn_count` is shrink-only and counts public functions that only look up
/// the window's store and forward to it (no cross-store coordination).
const ROOT_FILE_LIMITS: &[(&str, usize, usize, usize)] = &[
    ("root/backup.rs", 5, 0, 3),
    ("root/cast.rs", 31, 0, 25),
    ("root/channels_list.rs", 13, 0, 11),
    ("root/chooser.rs", 15, 0, 13),
    ("root/chrome.rs", 30, 0, 23),
    ("root/epg_sources.rs", 1, 0, 1),
    ("root/external_player.rs", 12, 0, 11),
    ("root/favorites_editor.rs", 2, 0, 1),
    ("root/guide.rs", 32, 0, 31),
    ("root/live_tune.rs", 20, 0, 0),
    ("root/media.rs", 15, 0, 14),
    ("root/menu.rs", 28, 0, 25),
    ("root/multiview.rs", 27, 0, 24),
    ("root/organization.rs", 22, 0, 18),
    ("root/panels.rs", 19, 0, 17),
    ("root/pip.rs", 16, 0, 15),
    ("root/play_bar.rs", 11, 0, 10),
    ("root/player.rs", 20, 0, 13),
    ("root/player_windows.rs", 16, 0, 15),
    ("root/playlists.rs", 7, 0, 5),
    ("root/rate_match.rs", 7, 0, 4),
    ("root/recordings.rs", 19, 0, 18),
    ("root/remote_editor.rs", 2, 0, 1),
    ("root/search.rs", 11, 0, 9),
    ("root/settings_screen.rs", 9, 0, 6),
    ("root/shared.rs", 28, 0, 26),
    ("root/updates.rs", 8, 0, 7),
    ("root/vod.rs", 5, 0, 0),
    ("root/wizard.rs", 3, 0, 3),
];
/// Shrink-only list of shipped files outside `shell/`, `root/`, and `stores/`
/// that name `WindowStores`. Features that need another feature's store call a
/// `root::*` operation instead so `WindowStores` never becomes the next `Ui`.
const WINDOW_STORES_OUTSIDE_SHELL_AND_ROOT: &[&str] = &["guide/lists.rs", "wiring/navigation.rs"];

const CONVERTED_STORES: &[ConvertedStore] = &[
    ConvertedStore {
        name: "backup",
        store_files: &["stores/backup.rs"],
        page_files: &["library_ui/backup.rs"],
        port_files: &["shell/ports/backup.rs"],
    },
    ConvertedStore {
        name: "cast",
        store_files: &["stores/cast.rs"],
        page_files: &["screens/airplay.rs", "screens/cast_pairing.rs"],
        port_files: &["shell/ports/cast.rs"],
    },
    ConvertedStore {
        name: "channels_list",
        store_files: &["stores/channels_list.rs"],
        page_files: &["screens/channels_view.rs"],
        port_files: &[],
    },
    ConvertedStore {
        name: "chooser",
        store_files: &["stores/chooser.rs"],
        page_files: &["shell/chooser.rs"],
        port_files: &["shell/ports/chooser.rs"],
    },
    ConvertedStore {
        name: "chrome",
        store_files: &["stores/chrome.rs"],
        page_files: &[],
        port_files: &[],
    },
    ConvertedStore {
        name: "custom_groups",
        store_files: &["stores/custom_groups.rs"],
        page_files: &["library_ui/custom_groups.rs"],
        port_files: &["shell/ports/custom_groups.rs"],
    },
    ConvertedStore {
        name: "epg_sources",
        store_files: &["stores/epg_sources.rs"],
        page_files: &["library_ui/epg_sources_view.rs"],
        port_files: &["shell/ports/epg_sources.rs"],
    },
    ConvertedStore {
        name: "external_player",
        store_files: &["stores/external_player.rs"],
        page_files: &[],
        port_files: &[],
    },
    ConvertedStore {
        name: "favorites_editor",
        store_files: &["stores/favorites_editor.rs"],
        page_files: &["guide/fav_editor.rs"],
        port_files: &["shell/ports/favorites_editor.rs"],
    },
    ConvertedStore {
        name: "guide",
        store_files: &["stores/guide.rs"],
        page_files: &[],
        port_files: &[],
    },
    ConvertedStore {
        name: "guide_assign",
        store_files: &["stores/guide_assign.rs"],
        page_files: &["library_ui/guide_assign_view.rs"],
        port_files: &["shell/ports/guide_assign.rs"],
    },
    ConvertedStore {
        name: "guide_inspect",
        store_files: &["stores/guide_inspect.rs"],
        page_files: &["library_ui/guide_inspect_view.rs"],
        port_files: &["shell/ports/guide_inspect.rs"],
    },
    ConvertedStore {
        name: "guide_repair",
        store_files: &["stores/guide_repair.rs"],
        page_files: &["library_ui/guide_repair_view.rs"],
        port_files: &["shell/ports/guide_repair.rs"],
    },
    ConvertedStore {
        name: "media",
        store_files: &["stores/media.rs"],
        page_files: &[],
        port_files: &[],
    },
    ConvertedStore {
        name: "menu",
        store_files: &["stores/menu.rs"],
        page_files: &["shell/menu_view.rs"],
        port_files: &["shell/ports/menu.rs"],
    },
    ConvertedStore {
        name: "multiview",
        store_files: &["stores/multiview.rs"],
        page_files: &[],
        port_files: &[],
    },
    ConvertedStore {
        name: "organization",
        store_files: &["stores/organization.rs"],
        page_files: &["library_ui/organization_view.rs"],
        port_files: &["shell/ports/organization.rs"],
    },
    ConvertedStore {
        name: "panels",
        store_files: &["stores/panels.rs"],
        page_files: &[],
        port_files: &[],
    },
    ConvertedStore {
        name: "parental",
        store_files: &["stores/parental.rs"],
        page_files: &["screens/parental_view.rs"],
        port_files: &["shell/ports/parental.rs"],
    },
    ConvertedStore {
        name: "pip",
        store_files: &["stores/pip.rs"],
        page_files: &[],
        port_files: &[],
    },
    ConvertedStore {
        name: "play_bar",
        store_files: &["stores/play_bar.rs"],
        page_files: &[],
        port_files: &[],
    },
    ConvertedStore {
        name: "player",
        store_files: &["stores/player.rs"],
        page_files: &[],
        port_files: &[],
    },
    ConvertedStore {
        name: "player_windows",
        store_files: &["stores/player_windows.rs"],
        page_files: &[],
        port_files: &[],
    },
    ConvertedStore {
        name: "playlists",
        store_files: &["stores/playlists.rs"],
        page_files: &[
            "library_ui/playlists_view.rs",
            "library_ui/playlists_view/details_card.rs",
        ],
        port_files: &["shell/ports/playlists.rs"],
    },
    ConvertedStore {
        name: "rate_match",
        store_files: &["stores/rate_match.rs"],
        page_files: &["playback/rate_match.rs"],
        port_files: &[],
    },
    ConvertedStore {
        name: "recordings",
        store_files: &["stores/recordings.rs"],
        page_files: &[
            "screens/recordings_view.rs",
            "screens/recordings_view/rows.rs",
            "screens/recordings_view/style.rs",
        ],
        port_files: &["shell/ports/recordings.rs"],
    },
    ConvertedStore {
        name: "remote_editor",
        store_files: &["stores/remote_editor.rs"],
        page_files: &["shell/remote_editor.rs"],
        port_files: &["shell/ports/remote_editor.rs"],
    },
    ConvertedStore {
        name: "search",
        store_files: &["stores/search.rs"],
        page_files: &["screens/search_view.rs"],
        port_files: &["shell/ports/search.rs"],
    },
    ConvertedStore {
        name: "settings",
        store_files: &["stores/settings_screen.rs"],
        page_files: &[
            "screens/settings_view.rs",
            "screens/settings_view/view.rs",
            "screens/settings_view/editors.rs",
        ],
        port_files: &["shell/ports/settings.rs"],
    },
    ConvertedStore {
        name: "shared",
        store_files: &["stores/shared.rs"],
        page_files: &[],
        port_files: &[],
    },
    ConvertedStore {
        name: "updates",
        store_files: &["stores/updates.rs"],
        page_files: &["screens/updates_view.rs"],
        port_files: &["shell/ports/updates.rs"],
    },
    ConvertedStore {
        name: "vod",
        store_files: &["stores/vod.rs"],
        page_files: &[
            "screens/vod_view.rs",
            "screens/vod_view/browser.rs",
            "screens/vod_view/empty.rs",
        ],
        port_files: &["shell/ports/vod.rs"],
    },
    ConvertedStore {
        name: "wizard",
        store_files: &["stores/wizard.rs"],
        page_files: &[
            "library_ui/wizard_view.rs",
            "library_ui/wizard_view/entry.rs",
        ],
        port_files: &["shell/ports/wizard.rs"],
    },
];

/// Checked-in `(caller_file, operation)` edges into `crate::stores::*` and
/// `crate::root::*`. Every new edge requires a stated reason in the PR so a
/// forwarding root cannot hide coupling.
const STORE_ROOT_OPERATION_EDGES: &[(&str, &str)] = &[
    (
        "guide/fav_editor.rs",
        "stores::favorites_editor::FavoritesEditorStore",
    ),
    ("guide/grid.rs", "root::chrome::back_controls"),
    ("guide/grid.rs", "root::chrome::keys_shown"),
    ("guide/grid.rs", "root::chrome::kit"),
    ("guide/grid.rs", "root::chrome::mode"),
    ("guide/grid.rs", "root::chrome::surface"),
    ("guide/grid.rs", "root::chrome::touch_hook"),
    ("guide/grid.rs", "root::chrome::touched"),
    ("guide/grid.rs", "root::guide::GuideCommand"),
    ("guide/grid.rs", "root::guide::command"),
    ("guide/grid.rs", "root::guide::focus"),
    ("guide/grid.rs", "root::guide::focus_channel_untracked"),
    ("guide/grid.rs", "root::guide::focus_now"),
    ("guide/grid.rs", "root::guide::focus_pane"),
    ("guide/grid.rs", "root::guide::focus_untracked"),
    ("guide/grid.rs", "root::guide::list_channel"),
    ("guide/grid.rs", "root::guide::list_entry"),
    ("guide/grid.rs", "root::guide::list_len"),
    ("guide/grid.rs", "root::guide::list_rc"),
    ("guide/grid.rs", "root::organization::drag_callbacks"),
    ("guide/grid.rs", "root::organization::guide_order"),
    ("guide/grid.rs", "root::organization::guide_order_focus"),
    ("guide/grid.rs", "root::organization::guide_order_keys"),
    ("guide/grid.rs", "root::organization::guide_order_open"),
    ("guide/grid.rs", "root::organization::guide_order_scope"),
    (
        "guide/grid.rs",
        "root::organization::invalidate_changed_guide_order",
    ),
    ("guide/grid.rs", "root::shared::data_version"),
    ("guide/grid.rs", "root::shared::guide_data"),
    ("guide/grid.rs", "root::shared::theme"),
    ("guide/grid/cell.rs", "root::chrome::keys_shown"),
    ("guide/grid/cell.rs", "root::chrome::mode"),
    ("guide/grid/cell.rs", "root::chrome::touched"),
    ("guide/grid/cell.rs", "root::guide::GuideCommand"),
    ("guide/grid/cell.rs", "root::guide::command"),
    ("guide/grid/cell.rs", "root::live_tune::watch_focused"),
    ("guide/grid/cell.rs", "root::recordings::badge"),
    ("guide/grid/cell.rs", "root::shared::guide_data"),
    ("guide/grid/cell.rs", "root::shared::theme"),
    ("guide/grid/channel.rs", "root::chrome::touched"),
    ("guide/grid/channel.rs", "root::guide::GuideCommand"),
    ("guide/grid/channel.rs", "root::guide::command"),
    ("guide/grid/channel.rs", "root::guide::focus_channel"),
    ("guide/grid/channel.rs", "root::guide::focus_now_untracked"),
    ("guide/grid/channel.rs", "root::live_tune::watch_focused"),
    (
        "guide/grid/channel.rs",
        "root::organization::draft_playlist",
    ),
    (
        "guide/grid/channel.rs",
        "root::organization::guide_order_open",
    ),
    ("guide/grid/channel.rs", "root::player::playing"),
    ("guide/grid/channel.rs", "root::shared::favorites_contains"),
    ("guide/grid/channel.rs", "root::shared::guide_data"),
    ("guide/grid/channel.rs", "root::shared::theme"),
    ("guide/grid/keys.rs", "root::guide::GuideCommand"),
    ("guide/grid/keys.rs", "root::guide::command"),
    ("guide/grid/pan.rs", "root::chrome::touched"),
    ("guide/grid/pan.rs", "root::guide::GuideCommand"),
    ("guide/grid/pan.rs", "root::guide::command"),
    ("guide/grid/pan.rs", "root::guide::focus"),
    ("guide/grid/pan.rs", "root::guide::focus_now_untracked"),
    ("guide/grid/pan.rs", "root::guide::focus_untracked"),
    ("guide/grid/pan.rs", "root::guide::focus_visible"),
    ("guide/grid/pan.rs", "root::guide::pan_anchor_untracked"),
    ("guide/grid/pan.rs", "root::shared::guide_data"),
    ("guide/grid/ruler.rs", "root::guide::focus_now"),
    (
        "guide/grid/ruler.rs",
        "root::organization::guide_order_open",
    ),
    ("guide/grid/ruler.rs", "root::shared::guide_data"),
    ("guide/grid/ruler.rs", "root::shared::theme"),
    ("guide/grid/wheel.rs", "root::chrome::pointer_input"),
    ("guide/guide_clock.rs", "root::guide::GuideCommand"),
    ("guide/guide_clock.rs", "root::guide::command"),
    ("guide/guide_clock.rs", "root::guide::focus_now"),
    ("guide/header.rs", "root::chrome::ChromeCommand"),
    ("guide/header.rs", "root::chrome::apply"),
    ("guide/header.rs", "root::chrome::back_controls"),
    ("guide/header.rs", "root::chrome::keys_shown"),
    ("guide/header.rs", "root::chrome::mode"),
    ("guide/header.rs", "root::chrome::stats"),
    ("guide/header.rs", "root::chrome::surface"),
    ("guide/header.rs", "root::chrome::touched"),
    ("guide/header.rs", "root::guide::focus"),
    ("guide/header.rs", "root::guide::focus_pane"),
    ("guide/header.rs", "root::organization::guide_order_open"),
    ("guide/header.rs", "root::organization::inline_order_open"),
    ("guide/header.rs", "root::panels::show_playing"),
    ("guide/header.rs", "root::player::facts"),
    ("guide/header.rs", "root::shared::data_version"),
    ("guide/header.rs", "root::shared::favorites_contains"),
    ("guide/header.rs", "root::shared::guide_data"),
    ("guide/header.rs", "root::shared::guide_pages"),
    ("guide/header.rs", "root::shared::library_shown"),
    ("guide/header.rs", "root::shared::library_version"),
    ("guide/header.rs", "root::shared::now_ms"),
    ("guide/header.rs", "root::shared::theme"),
    ("guide/lists.rs", "root::channels_list::set_state"),
    ("guide/lists.rs", "root::channels_list::state"),
    ("guide/lists.rs", "root::channels_list::state_untracked"),
    ("guide/lists.rs", "root::chrome::ChromeCommand"),
    ("guide/lists.rs", "root::chrome::apply"),
    ("guide/lists.rs", "root::chrome::mode"),
    ("guide/lists.rs", "root::chrome::mode_untracked"),
    ("guide/lists.rs", "root::guide::FocusStep"),
    ("guide/lists.rs", "root::guide::GuideCommand"),
    ("guide/lists.rs", "root::guide::bump_preview_wait"),
    ("guide/lists.rs", "root::guide::command"),
    ("guide/lists.rs", "root::guide::default_row"),
    ("guide/lists.rs", "root::guide::facts"),
    ("guide/lists.rs", "root::guide::focus"),
    ("guide/lists.rs", "root::guide::focus_channel"),
    ("guide/lists.rs", "root::guide::focus_pane"),
    ("guide/lists.rs", "root::guide::focus_preview"),
    ("guide/lists.rs", "root::guide::focus_untracked"),
    ("guide/lists.rs", "root::guide::list_channel"),
    ("guide/lists.rs", "root::guide::list_channel_untracked"),
    ("guide/lists.rs", "root::guide::list_entry"),
    ("guide/lists.rs", "root::guide::list_entry_untracked"),
    ("guide/lists.rs", "root::guide::list_rc"),
    ("guide/lists.rs", "root::guide::list_rc_untracked"),
    ("guide/lists.rs", "root::guide::preview_wait_matches"),
    ("guide/lists.rs", "root::guide::step_focus"),
    ("guide/lists.rs", "root::live_tune::watch_focused"),
    ("guide/lists.rs", "root::panels::show_playing"),
    ("guide/lists.rs", "root::player::facts"),
    ("guide/lists.rs", "root::player::surface"),
    ("guide/lists.rs", "root::recordings::open"),
    ("guide/lists.rs", "root::search::open"),
    ("guide/lists.rs", "root::settings_screen::open"),
    ("guide/lists.rs", "root::shared::any_vod"),
    ("guide/lists.rs", "root::shared::any_vod_untracked"),
    ("guide/lists.rs", "root::shared::data_version"),
    ("guide/lists.rs", "root::shared::guide_data"),
    ("guide/lists.rs", "root::shared::has_vod"),
    ("guide/lists.rs", "root::shared::has_vod_untracked"),
    ("guide/lists.rs", "root::shared::library_version"),
    ("guide/lists.rs", "stores::window::WindowStores"),
    ("guide/lists.rs", "stores::window::WindowStores.vod"),
    ("guide/missing_favorites.rs", "root::guide::list_entry"),
    ("guide/missing_favorites.rs", "root::guide::list_len"),
    (
        "guide/missing_favorites.rs",
        "root::organization::guide_order_open",
    ),
    ("guide/missing_favorites.rs", "root::shared::SharedCommand"),
    ("guide/missing_favorites.rs", "root::shared::apply"),
    ("guide/missing_favorites.rs", "root::shared::guide_data"),
    ("guide/missing_favorites.rs", "root::shared::list_version"),
    ("guide/rail.rs", "root::chrome::keys_shown"),
    ("guide/rail.rs", "root::chrome::surface"),
    ("guide/rail.rs", "root::chrome::touched"),
    ("guide/rail.rs", "root::guide::GuideCommand"),
    ("guide/rail.rs", "root::guide::command"),
    ("guide/rail.rs", "root::guide::focus"),
    ("guide/rail.rs", "root::guide::focus_untracked"),
    ("guide/rail.rs", "root::shared::theme"),
    ("library_ui/backup.rs", "stores::backup::BackupStore"),
    ("library_ui/backup.rs", "stores::backup::RestoreChoice"),
    (
        "library_ui/custom_groups.rs",
        "stores::custom_groups::ControlFact",
    ),
    (
        "library_ui/custom_groups.rs",
        "stores::custom_groups::CustomGroupsStatus",
    ),
    (
        "library_ui/custom_groups.rs",
        "stores::custom_groups::CustomGroupsStore",
    ),
    (
        "library_ui/custom_groups.rs",
        "stores::custom_groups::CustomGroupsSummary",
    ),
    (
        "library_ui/epg_sources_view.rs",
        "stores::epg_sources::EpgSourcesStore",
    ),
    (
        "library_ui/epg_sources_view.rs",
        "stores::epg_sources::GuideStatusFact",
    ),
    (
        "library_ui/guide_assign_view.rs",
        "stores::guide_assign::GuideAssignStore",
    ),
    (
        "library_ui/guide_assign_view.rs",
        "stores::guide_assign::NowFact",
    ),
    (
        "library_ui/guide_assign_view.rs",
        "stores::guide_assign::RowFact",
    ),
    (
        "library_ui/guide_inspect_view.rs",
        "stores::guide_inspect::GuideInspectStore",
    ),
    (
        "library_ui/guide_repair_view.rs",
        "stores::guide_repair::GuideRepairStore",
    ),
    (
        "library_ui/organization_view.rs",
        "stores::organization::OrganizationStore",
    ),
    (
        "library_ui/organization_view.rs",
        "stores::organization::block_kind",
    ),
    (
        "library_ui/organization_view.rs",
        "stores::organization::block_state",
    ),
    (
        "library_ui/organization_view.rs",
        "stores::organization::is_contents_hidden",
    ),
    (
        "library_ui/playlists_view.rs",
        "stores::playlists::PlaylistsStore",
    ),
    (
        "library_ui/playlists_view/details_card.rs",
        "stores::playlists::PlaylistsStore",
    ),
    ("library_ui/wizard_view.rs", "stores::wizard::WizardScreen"),
    ("library_ui/wizard_view.rs", "stores::wizard::WizardStore"),
    (
        "library_ui/wizard_view/entry.rs",
        "stores::wizard::WizardStore",
    ),
    (
        "playback/archive_playback.rs",
        "root::chrome::ChromeCommand",
    ),
    ("playback/archive_playback.rs", "root::chrome::apply"),
    (
        "playback/archive_playback.rs",
        "root::external_player::request_untracked",
    ),
    (
        "playback/archive_playback.rs",
        "root::guide::focus_now_untracked",
    ),
    (
        "playback/archive_playback.rs",
        "root::guide::list_entry_untracked",
    ),
    (
        "playback/archive_playback.rs",
        "root::live_tune::live_target",
    ),
    ("playback/archive_playback.rs", "root::panels::show_playing"),
    (
        "playback/archive_playback.rs",
        "root::player::playback_untracked",
    ),
    ("playback/archive_playback.rs", "root::player::player"),
    (
        "playback/archive_playback.rs",
        "root::player::playing_untracked",
    ),
    ("playback/browse_playback.rs", "root::channels_list::close"),
    ("playback/browse_playback.rs", "root::channels_list::follow"),
    (
        "playback/browse_playback.rs",
        "root::channels_list::is_open",
    ),
    ("playback/browse_playback.rs", "root::channels_list::state"),
    ("playback/browse_playback.rs", "root::chrome::ChromeCommand"),
    ("playback/browse_playback.rs", "root::chrome::apply"),
    ("playback/browse_playback.rs", "root::chrome::mode"),
    (
        "playback/browse_playback.rs",
        "root::chrome::mode_untracked",
    ),
    ("playback/browse_playback.rs", "root::guide::GuideCommand"),
    ("playback/browse_playback.rs", "root::guide::autoplay_held"),
    (
        "playback/browse_playback.rs",
        "root::guide::browse_deadline_untracked",
    ),
    (
        "playback/browse_playback.rs",
        "root::guide::browse_playback_untracked",
    ),
    ("playback/browse_playback.rs", "root::guide::browse_tick"),
    ("playback/browse_playback.rs", "root::guide::command"),
    ("playback/browse_playback.rs", "root::guide::focus"),
    ("playback/browse_playback.rs", "root::guide::focus_pane"),
    ("playback/browse_playback.rs", "root::guide::list_channel"),
    ("playback/browse_playback.rs", "root::guide::list_len"),
    (
        "playback/browse_playback.rs",
        "root::guide::list_rc_untracked",
    ),
    ("playback/browse_playback.rs", "root::guide::pan_anchor"),
    (
        "playback/browse_playback.rs",
        "root::guide::pan_anchor_untracked",
    ),
    ("playback/browse_playback.rs", "root::panels::show_playing"),
    ("playback/browse_playback.rs", "root::player::PlayerCommand"),
    ("playback/browse_playback.rs", "root::player::command"),
    ("playback/browse_playback.rs", "root::player::pending_zap"),
    ("playback/browse_playback.rs", "root::player::playback"),
    (
        "playback/browse_playback.rs",
        "root::player::playback_untracked",
    ),
    ("playback/browse_playback.rs", "root::player::playing"),
    (
        "playback/browse_playback.rs",
        "root::player::playing_untracked",
    ),
    (
        "playback/browse_playback.rs",
        "root::player::touch_zapped_untracked",
    ),
    ("playback/browse_playback.rs", "root::shared::guide_data"),
    (
        "playback/browse_playback.rs",
        "root::shared::library_catalog_shown",
    ),
    ("playback/browse_playback.rs", "root::shared::library_shown"),
    (
        "playback/browse_playback.rs",
        "root::shared::library_shown_untracked",
    ),
    ("playback/browse_playback.rs", "root::shared::now_ms"),
    ("playback/external_player.rs", "root::chrome::ChromeCommand"),
    ("playback/external_player.rs", "root::chrome::apply"),
    (
        "playback/external_player.rs",
        "root::chrome::mode_untracked",
    ),
    (
        "playback/external_player.rs",
        "root::external_player::ExternalTransport",
    ),
    (
        "playback/external_player.rs",
        "root::external_player::activate",
    ),
    (
        "playback/external_player.rs",
        "root::external_player::active",
    ),
    (
        "playback/external_player.rs",
        "root::external_player::clear_active",
    ),
    (
        "playback/external_player.rs",
        "root::external_player::clear_pending",
    ),
    (
        "playback/external_player.rs",
        "root::external_player::is_active",
    ),
    (
        "playback/external_player.rs",
        "root::external_player::is_playing",
    ),
    (
        "playback/external_player.rs",
        "root::external_player::mark_pending",
    ),
    (
        "playback/external_player.rs",
        "root::external_player::pending_target",
    ),
    (
        "playback/external_player.rs",
        "root::external_player::request_untracked",
    ),
    (
        "playback/external_player.rs",
        "root::external_player::supersede",
    ),
    (
        "playback/external_player.rs",
        "root::guide::list_entry_untracked",
    ),
    (
        "playback/external_player.rs",
        "root::live_tune::live_target",
    ),
    (
        "playback/external_player.rs",
        "root::player::playback_untracked",
    ),
    (
        "playback/external_player.rs",
        "root::player::playing_untracked",
    ),
    ("playback/external_player.rs", "root::player::surface"),
    (
        "playback/interruption.rs",
        "root::multiview::MultiviewCommand",
    ),
    ("playback/interruption.rs", "root::multiview::command"),
    ("playback/interruption.rs", "root::multiview::is_open"),
    ("playback/interruption.rs", "root::multiview::tile_on"),
    ("playback/interruption.rs", "root::player::PlayerCommand"),
    ("playback/interruption.rs", "root::player::command"),
    ("playback/interruption.rs", "root::player::paused"),
    ("playback/interruption.rs", "root::player::player"),
    (
        "playback/interruption.rs",
        "root::player::report_interruption",
    ),
    ("playback/media.rs", "root::player::player"),
    ("playback/multiview.rs", "root::cast::is_remote"),
    ("playback/multiview.rs", "root::channels_list::close"),
    ("playback/multiview.rs", "root::chrome::keys_shown"),
    ("playback/multiview.rs", "root::chrome::mode_untracked"),
    ("playback/multiview.rs", "root::multiview::MultiviewCommand"),
    ("playback/multiview.rs", "root::multiview::MultiviewStep"),
    ("playback/multiview.rs", "root::multiview::audible_surface"),
    ("playback/multiview.rs", "root::multiview::command"),
    ("playback/multiview.rs", "root::multiview::detour"),
    ("playback/multiview.rs", "root::multiview::is_open"),
    ("playback/multiview.rs", "root::multiview::layout_for"),
    ("playback/multiview.rs", "root::multiview::pick_from"),
    ("playback/multiview.rs", "root::multiview::picking"),
    (
        "playback/multiview.rs",
        "root::multiview::replacing_surface",
    ),
    ("playback/multiview.rs", "root::multiview::session"),
    ("playback/multiview.rs", "root::multiview::step"),
    ("playback/multiview.rs", "root::multiview::tile_on"),
    ("playback/multiview.rs", "root::multiview::tile_paused"),
    (
        "playback/multiview.rs",
        "root::multiview::tile_surfaces_untracked",
    ),
    ("playback/multiview.rs", "root::panels::PanelCommand"),
    ("playback/multiview.rs", "root::panels::command"),
    ("playback/multiview.rs", "root::panels::show_playing"),
    ("playback/multiview.rs", "root::play_bar::hide"),
    ("playback/multiview.rs", "root::player::PlayerCommand"),
    ("playback/multiview.rs", "root::player::command"),
    ("playback/multiview.rs", "root::player::paused_untracked"),
    ("playback/multiview.rs", "root::player::playback_untracked"),
    ("playback/multiview.rs", "root::player::playing"),
    ("playback/multiview.rs", "root::player::playing_untracked"),
    ("playback/multiview.rs", "root::player::surface"),
    (
        "playback/multiview.rs",
        "root::player_windows::WindowCommand",
    ),
    ("playback/multiview.rs", "root::player_windows::audible"),
    (
        "playback/multiview.rs",
        "root::player_windows::audible_untracked",
    ),
    ("playback/multiview.rs", "root::player_windows::command"),
    ("playback/multiview.rs", "root::player_windows::on_surface"),
    ("playback/multiview.rs", "root::player_windows::sessions"),
    ("playback/multiview.rs", "root::search::open_to_pick"),
    ("playback/multiview.rs", "root::shared::account_streams"),
    ("playback/multiview.rs", "root::shared::settings_version"),
    (
        "playback/multiview/lifecycle.rs",
        "root::chrome::ChromeCommand",
    ),
    ("playback/multiview/lifecycle.rs", "root::chrome::apply"),
    (
        "playback/multiview/lifecycle.rs",
        "root::chrome::keys_shown",
    ),
    ("playback/multiview/lifecycle.rs", "root::chrome::mode"),
    (
        "playback/multiview/lifecycle.rs",
        "root::multiview::MultiviewCommand",
    ),
    (
        "playback/multiview/lifecycle.rs",
        "root::multiview::command",
    ),
    (
        "playback/multiview/lifecycle.rs",
        "root::multiview::retain_surfaces",
    ),
    ("playback/multiview/lifecycle.rs", "root::multiview::state"),
    (
        "playback/multiview/lifecycle.rs",
        "root::multiview::state_untracked",
    ),
    (
        "playback/multiview/lifecycle.rs",
        "root::player::PlayerCommand",
    ),
    ("playback/multiview/lifecycle.rs", "root::player::command"),
    ("playback/multiview/lifecycle.rs", "root::player::playback"),
    ("playback/multiview/lifecycle.rs", "root::player::player"),
    ("playback/multiview/lifecycle.rs", "root::player::playing"),
    (
        "playback/multiview/lifecycle.rs",
        "root::player::set_surface_channel",
    ),
    ("playback/multiview/lifecycle.rs", "root::search::close"),
    ("playback/multiview/lifecycle.rs", "root::search::picking"),
    ("playback/multiview/pointer.rs", "root::chrome::keys_shown"),
    ("playback/multiview/pointer.rs", "root::chrome::mode"),
    ("playback/multiview/pointer.rs", "root::chrome::touched"),
    (
        "playback/multiview/pointer.rs",
        "root::multiview::MultiviewStep",
    ),
    ("playback/multiview/pointer.rs", "root::multiview::state"),
    (
        "playback/multiview/pointer.rs",
        "root::multiview::state_untracked",
    ),
    ("playback/multiview/pointer.rs", "root::play_bar::shown"),
    ("playback/multiview_picker.rs", "root::chrome::keys_shown"),
    ("playback/multiview_picker.rs", "root::chrome::kit"),
    ("playback/multiview_picker.rs", "root::chrome::touch_hook"),
    ("playback/multiview_picker.rs", "root::chrome::touched"),
    ("playback/multiview_picker.rs", "root::guide::focus_now"),
    (
        "playback/multiview_picker.rs",
        "root::guide::list_entry_untracked",
    ),
    (
        "playback/multiview_picker.rs",
        "root::multiview::PickerCommand",
    ),
    (
        "playback/multiview_picker.rs",
        "root::multiview::pick_is_replace",
    ),
    (
        "playback/multiview_picker.rs",
        "root::multiview::picker_back",
    ),
    (
        "playback/multiview_picker.rs",
        "root::multiview::picker_catalog",
    ),
    (
        "playback/multiview_picker.rs",
        "root::multiview::picker_command",
    ),
    (
        "playback/multiview_picker.rs",
        "root::multiview::picker_is_open",
    ),
    (
        "playback/multiview_picker.rs",
        "root::multiview::picker_is_open_untracked",
    ),
    (
        "playback/multiview_picker.rs",
        "root::multiview::picker_state",
    ),
    (
        "playback/multiview_picker.rs",
        "root::multiview::picking_tracked",
    ),
    ("playback/multiview_picker.rs", "root::shared::data_version"),
    ("playback/multiview_picker.rs", "root::shared::list_version"),
    ("playback/multiview_view.rs", "root::chrome::keys_shown"),
    ("playback/multiview_view.rs", "root::chrome::touched"),
    ("playback/multiview_view.rs", "root::media::is_local_muted"),
    ("playback/multiview_view.rs", "root::multiview::state"),
    ("playback/multiview_view.rs", "root::player::player"),
    (
        "playback/multiview_view.rs",
        "root::player_windows::audible",
    ),
    ("playback/multiview_view.rs", "root::shared::guide_data"),
    ("playback/multiview_view.rs", "root::shared::now_ms"),
    ("playback/multiview_view.rs", "root::shared::theme"),
    (
        "playback/multiview_view/chrome.rs",
        "root::chrome::keys_shown",
    ),
    (
        "playback/multiview_view/chrome.rs",
        "root::player_windows::audible",
    ),
    (
        "playback/multiview_view/chrome.rs",
        "root::shared::data_version",
    ),
    ("playback/multiview_view/chrome.rs", "root::shared::theme"),
    (
        "playback/multiview_view/menu.rs",
        "root::chrome::keys_shown",
    ),
    ("playback/multiview_view/menu.rs", "root::shared::theme"),
    ("playback/on_demand.rs", "root::player::player"),
    ("playback/on_demand.rs", "root::player::try_player"),
    ("playback/on_demand.rs", "root::vod::observe"),
    ("playback/pacing.rs", "root::player::player"),
    ("playback/panels.rs", "root::chrome::keys_shown"),
    ("playback/panels.rs", "root::chrome::surface"),
    ("playback/panels.rs", "root::chrome::touched"),
    ("playback/panels.rs", "root::guide::focus"),
    ("playback/panels.rs", "root::guide::focus_pane"),
    ("playback/panels.rs", "root::guide::list_entry"),
    ("playback/panels.rs", "root::shared::guide_data"),
    ("playback/panels.rs", "root::shared::theme"),
    ("playback/pip.rs", "root::cast::is_remote"),
    ("playback/pip.rs", "root::channels_list::close"),
    ("playback/pip.rs", "root::channels_list::is_open_untracked"),
    ("playback/pip.rs", "root::chrome::ChromeCommand"),
    ("playback/pip.rs", "root::chrome::apply"),
    ("playback/pip.rs", "root::chrome::mode"),
    ("playback/pip.rs", "root::panels::PanelCommand"),
    ("playback/pip.rs", "root::panels::command"),
    ("playback/pip.rs", "root::pip::active"),
    ("playback/pip.rs", "root::pip::apply_report"),
    ("playback/pip.rs", "root::pip::beside_app"),
    ("playback/pip.rs", "root::pip::can_enter"),
    ("playback/pip.rs", "root::pip::configure_desktop"),
    ("playback/pip.rs", "root::pip::configure_unsupported"),
    ("playback/pip.rs", "root::pip::disabled_reason_untracked"),
    ("playback/pip.rs", "root::pip::in_window"),
    ("playback/pip.rs", "root::pip::in_window_untracked"),
    ("playback/pip.rs", "root::pip::prop"),
    ("playback/pip.rs", "root::pip::request"),
    ("playback/pip.rs", "root::pip::supported"),
    ("playback/pip.rs", "root::pip::ui_shown"),
    ("playback/pip.rs", "root::play_bar::hide"),
    ("playback/pip.rs", "root::player::playing"),
    ("playback/pip.rs", "root::player::surface"),
    ("playback/pip.rs", "root::shared::settings_version"),
    ("playback/pip_window.rs", "root::chrome::touched"),
    ("playback/pip_window.rs", "root::player::PlayerCommand"),
    ("playback/pip_window.rs", "root::player::command"),
    ("playback/pip_window.rs", "root::player::paused"),
    ("playback/pip_window.rs", "root::player::player"),
    ("playback/pip_window.rs", "root::player::surface"),
    ("playback/pip_window.rs", "root::shared::now_ms"),
    ("playback/play_bar.rs", "root::cast::airplay_beside_cast"),
    ("playback/play_bar.rs", "root::cast::airplay_in_use"),
    ("playback/play_bar.rs", "root::cast::airplay_offered"),
    ("playback/play_bar.rs", "root::cast::airplay_overlay"),
    ("playback/play_bar.rs", "root::cast::available"),
    ("playback/play_bar.rs", "root::cast::bump_airplay_menu"),
    ("playback/play_bar.rs", "root::cast::is_busy"),
    ("playback/play_bar.rs", "root::cast::is_remote"),
    ("playback/play_bar.rs", "root::cast::open"),
    ("playback/play_bar.rs", "root::cast::paused"),
    ("playback/play_bar.rs", "root::cast::paused_intent"),
    ("playback/play_bar.rs", "root::cast::picker_open"),
    ("playback/play_bar.rs", "root::cast::select_airplay"),
    ("playback/play_bar.rs", "root::cast::supports"),
    ("playback/play_bar.rs", "root::channels_list::open"),
    ("playback/play_bar.rs", "root::chooser::is_any_open"),
    ("playback/play_bar.rs", "root::chooser::open_kind"),
    ("playback/play_bar.rs", "root::chooser::open_kind_untracked"),
    ("playback/play_bar.rs", "root::chrome::back_controls"),
    ("playback/play_bar.rs", "root::chrome::keys_shown"),
    ("playback/play_bar.rs", "root::chrome::mode"),
    ("playback/play_bar.rs", "root::chrome::touched"),
    ("playback/play_bar.rs", "root::media::audible_volume"),
    ("playback/play_bar.rs", "root::media::is_muted"),
    ("playback/play_bar.rs", "root::media::set_volume"),
    ("playback/play_bar.rs", "root::media::toggle_mute"),
    ("playback/play_bar.rs", "root::media::volume_level"),
    ("playback/play_bar.rs", "root::menu::is_description_open"),
    (
        "playback/play_bar.rs",
        "root::menu::is_description_open_untracked",
    ),
    ("playback/play_bar.rs", "root::menu::open_description"),
    ("playback/play_bar.rs", "root::panels::PanelCommand"),
    ("playback/play_bar.rs", "root::panels::command"),
    ("playback/play_bar.rs", "root::panels::shown_untracked"),
    ("playback/play_bar.rs", "root::play_bar::PlayBarCommand"),
    ("playback/play_bar.rs", "root::play_bar::clear_size_if_live"),
    ("playback/play_bar.rs", "root::play_bar::command"),
    ("playback/play_bar.rs", "root::play_bar::focus"),
    ("playback/play_bar.rs", "root::play_bar::focus_untracked"),
    ("playback/play_bar.rs", "root::play_bar::hide"),
    ("playback/play_bar.rs", "root::play_bar::set_size"),
    ("playback/play_bar.rs", "root::play_bar::shown"),
    ("playback/play_bar.rs", "root::play_bar::shown_untracked"),
    ("playback/play_bar.rs", "root::play_bar::size"),
    ("playback/play_bar.rs", "root::player::playback"),
    ("playback/play_bar.rs", "root::player::player"),
    ("playback/play_bar.rs", "root::player::playing"),
    ("playback/play_bar.rs", "root::player::playing_untracked"),
    ("playback/play_bar.rs", "root::recordings::recording_active"),
    ("playback/play_bar.rs", "root::recordings::remember"),
    ("playback/play_bar.rs", "root::recordings::toggle_current"),
    ("playback/play_bar.rs", "root::search::open"),
    ("playback/play_bar.rs", "root::shared::favorites_contains"),
    ("playback/play_bar.rs", "root::shared::theme"),
    ("playback/play_bar.rs", "root::vod::returns_to"),
    ("playback/play_bar/info.rs", "root::player::paused"),
    ("playback/play_bar/info.rs", "root::player::playback"),
    ("playback/play_bar/info.rs", "root::player::player"),
    ("playback/play_bar/info.rs", "root::player::playing"),
    ("playback/play_bar/progress.rs", "root::guide::focus_now"),
    ("playback/play_bar/progress.rs", "root::player::playback"),
    ("playback/play_bar/progress.rs", "root::player::playing"),
    ("playback/play_bar/progress.rs", "root::shared::guide_data"),
    ("playback/play_bar/progress.rs", "root::shared::theme"),
    ("playback/player.rs", "root::cast::hold_paused"),
    ("playback/player.rs", "root::cast::is_remote"),
    ("playback/player.rs", "root::cast::local_blocked"),
    ("playback/player.rs", "root::cast::paused_now"),
    ("playback/player.rs", "root::cast::set_paused"),
    ("playback/player.rs", "root::chrome::ChromeCommand"),
    ("playback/player.rs", "root::chrome::apply"),
    ("playback/player.rs", "root::chrome::mode_untracked"),
    ("playback/player.rs", "root::guide::GuideCommand"),
    ("playback/player.rs", "root::guide::command"),
    (
        "playback/player.rs",
        "root::live_tune::admit_and_reserve_for_play",
    ),
    ("playback/player.rs", "root::live_tune::admitted"),
    ("playback/player.rs", "root::live_tune::live_target"),
    ("playback/player.rs", "root::live_tune::try_reserve_viewing"),
    ("playback/player.rs", "root::live_tune::tune"),
    ("playback/player.rs", "root::live_tune::tune_with_grant"),
    ("playback/player.rs", "root::multiview::MultiviewCommand"),
    ("playback/player.rs", "root::multiview::command"),
    ("playback/player.rs", "root::panels::show_playing"),
    ("playback/player.rs", "root::player::PlayerCommand"),
    ("playback/player.rs", "root::player::command"),
    ("playback/player.rs", "root::player::paused"),
    ("playback/player.rs", "root::player::paused_untracked"),
    ("playback/player.rs", "root::player::playback_untracked"),
    ("playback/player.rs", "root::player::player"),
    ("playback/player.rs", "root::player::playing_untracked"),
    ("playback/player.rs", "root::player::surface"),
    ("playback/player.rs", "root::player::try_player"),
    ("playback/player.rs", "root::player_windows::WindowCommand"),
    ("playback/player.rs", "root::player_windows::command"),
    ("playback/player.rs", "root::shared::SharedCommand"),
    ("playback/player.rs", "root::shared::apply"),
    ("playback/player.rs", "root::shared::data_version"),
    (
        "playback/player.rs",
        "root::shared::library_shown_untracked",
    ),
    ("playback/player.rs", "root::shared::now_ms"),
    ("playback/player.rs", "root::wizard::is_open_untracked"),
    ("playback/player/recover.rs", "root::player::PlayerCommand"),
    ("playback/player/recover.rs", "root::player::command"),
    (
        "playback/player/recover.rs",
        "root::player::playback_untracked",
    ),
    ("playback/player/recover.rs", "root::player::player"),
    (
        "playback/player/recover.rs",
        "root::player::playing_untracked",
    ),
    ("playback/player/recover.rs", "root::player::surface"),
    ("playback/player/recover.rs", "root::player::try_player"),
    ("playback/player/recover.rs", "root::shared::now_ms"),
    ("playback/player/resume.rs", "root::chrome::ChromeCommand"),
    ("playback/player/resume.rs", "root::chrome::apply"),
    ("playback/player/resume.rs", "root::chrome::mode_untracked"),
    ("playback/player/resume.rs", "root::panels::show_playing"),
    ("playback/player/resume.rs", "root::player::PlayerCommand"),
    ("playback/player/resume.rs", "root::player::command"),
    ("playback/player/resume.rs", "root::player::player"),
    (
        "playback/player/resume.rs",
        "root::player::playing_untracked",
    ),
    ("playback/player/resume.rs", "root::player::try_player"),
    ("playback/player/resume.rs", "root::shared::now_ms"),
    (
        "playback/player/resume.rs",
        "root::wizard::is_open_untracked",
    ),
    ("playback/player/watch_time.rs", "root::chrome::mode"),
    ("playback/player/watch_time.rs", "root::guide::focus"),
    ("playback/player/watch_time.rs", "root::player::paused"),
    ("playback/player/watch_time.rs", "root::player::playback"),
    ("playback/player/watch_time.rs", "root::player::player"),
    ("playback/player/watch_time.rs", "root::player::playing"),
    ("playback/player/watch_time.rs", "root::player::surface"),
    ("playback/player/watch_time.rs", "root::player::try_player"),
    ("playback/player/watch_time.rs", "root::shared::now_ms"),
    ("playback/player_keys.rs", "root::cast::is_remote"),
    ("playback/player_keys.rs", "root::cast::stop"),
    ("playback/player_keys.rs", "root::channels_list::open"),
    ("playback/player_keys.rs", "root::chrome::ChromeCommand"),
    ("playback/player_keys.rs", "root::chrome::apply"),
    ("playback/player_keys.rs", "root::chrome::mode"),
    ("playback/player_keys.rs", "root::chrome::mode_untracked"),
    ("playback/player_keys.rs", "root::guide::focus_channel"),
    ("playback/player_keys.rs", "root::guide::list_rc"),
    ("playback/player_keys.rs", "root::panels::PanelCommand"),
    ("playback/player_keys.rs", "root::panels::captures_input"),
    ("playback/player_keys.rs", "root::panels::command"),
    ("playback/player_keys.rs", "root::panels::select"),
    ("playback/player_keys.rs", "root::player::PlayerCommand"),
    ("playback/player_keys.rs", "root::player::command"),
    (
        "playback/player_keys.rs",
        "root::player::pending_zap_untracked",
    ),
    (
        "playback/player_keys.rs",
        "root::player::playback_untracked",
    ),
    ("playback/player_keys.rs", "root::player::playing"),
    ("playback/player_keys.rs", "root::player::surface"),
    ("playback/player_keys.rs", "root::recordings::current"),
    ("playback/player_keys.rs", "root::recordings::open"),
    ("playback/player_keys.rs", "root::search::open"),
    ("playback/player_panels.rs", "root::chrome::keys_shown"),
    ("playback/player_panels.rs", "root::chrome::kit"),
    ("playback/player_panels.rs", "root::chrome::mode"),
    ("playback/player_panels.rs", "root::chrome::touched"),
    ("playback/player_panels.rs", "root::guide::focus_now"),
    ("playback/player_panels.rs", "root::media::delay_ms"),
    (
        "playback/player_panels.rs",
        "root::media::sleep_remaining_minutes",
    ),
    ("playback/player_panels.rs", "root::panels::PanelCommand"),
    ("playback/player_panels.rs", "root::panels::command"),
    ("playback/player_panels.rs", "root::panels::offer_controls"),
    ("playback/player_panels.rs", "root::panels::shown"),
    ("playback/player_panels.rs", "root::panels::snapshot"),
    ("playback/player_panels.rs", "root::pip::disabled_reason"),
    ("playback/player_panels.rs", "root::pip::offered_in_strip"),
    ("playback/player_panels.rs", "root::player::paused"),
    ("playback/player_panels.rs", "root::player::playback"),
    ("playback/player_panels.rs", "root::player::player"),
    ("playback/player_panels.rs", "root::player::playing"),
    ("playback/player_panels.rs", "root::player::surface"),
    ("playback/player_panels.rs", "root::recordings::available"),
    (
        "playback/player_panels.rs",
        "root::recordings::is_busy_or_starting",
    ),
    (
        "playback/player_panels.rs",
        "root::recordings::recording_active",
    ),
    (
        "playback/player_panels.rs",
        "root::shared::favorites_contains",
    ),
    ("playback/player_panels.rs", "root::shared::guide_data"),
    (
        "playback/player_panels.rs",
        "root::shared::settings_version",
    ),
    ("playback/player_panels.rs", "root::shared::theme"),
    ("playback/player_panels/card.rs", "root::guide::focus_now"),
    ("playback/player_panels/card.rs", "root::panels::snapshot"),
    ("playback/player_panels/card.rs", "root::player::playback"),
    ("playback/player_panels/card.rs", "root::player::player"),
    ("playback/player_panels/card.rs", "root::player::playing"),
    (
        "playback/player_panels/card.rs",
        "root::player::seek_target",
    ),
    ("playback/player_panels/card.rs", "root::shared::guide_data"),
    ("playback/player_panels/card.rs", "root::shared::theme"),
    (
        "playback/player_panels/status.rs",
        "root::chrome::keys_shown",
    ),
    ("playback/player_panels/status.rs", "root::chrome::mode"),
    ("playback/player_panels/status.rs", "root::chrome::touched"),
    (
        "playback/player_panels/status.rs",
        "root::panels::captures_input",
    ),
    ("playback/player_panels/status.rs", "root::player::playback"),
    ("playback/player_panels/status.rs", "root::player::player"),
    ("playback/player_panels/status.rs", "root::player::playing"),
    ("playback/player_panels/status.rs", "root::shared::now_ms"),
    ("playback/player_panels/status.rs", "root::shared::theme"),
    ("playback/player_windows.rs", "root::cast::airplay_picker"),
    ("playback/player_windows.rs", "root::chooser::close_silent"),
    ("playback/player_windows.rs", "root::chrome::ChromeCommand"),
    ("playback/player_windows.rs", "root::chrome::apply"),
    ("playback/player_windows.rs", "root::chrome::kit"),
    ("playback/player_windows.rs", "root::chrome::mode"),
    ("playback/player_windows.rs", "root::chrome::pointer_down"),
    ("playback/player_windows.rs", "root::chrome::touched"),
    ("playback/player_windows.rs", "root::guide::GuideCommand"),
    ("playback/player_windows.rs", "root::guide::command"),
    (
        "playback/player_windows.rs",
        "root::guide::focus_channel_untracked",
    ),
    ("playback/player_windows.rs", "root::guide::focus_now"),
    ("playback/player_windows.rs", "root::menu::close_silent"),
    ("playback/player_windows.rs", "root::multiview::session"),
    ("playback/player_windows.rs", "root::multiview::try_session"),
    (
        "playback/player_windows.rs",
        "root::organization::inline_layout",
    ),
    ("playback/player_windows.rs", "root::panels::PanelCommand"),
    ("playback/player_windows.rs", "root::panels::command"),
    ("playback/player_windows.rs", "root::player::PlayerCommand"),
    ("playback/player_windows.rs", "root::player::command"),
    ("playback/player_windows.rs", "root::player::paused"),
    ("playback/player_windows.rs", "root::player::player"),
    (
        "playback/player_windows.rs",
        "root::player::playing_untracked",
    ),
    ("playback/player_windows.rs", "root::player::surface"),
    (
        "playback/player_windows.rs",
        "root::player_windows::WindowCommand",
    ),
    (
        "playback/player_windows.rs",
        "root::player_windows::admit_auxiliary",
    ),
    (
        "playback/player_windows.rs",
        "root::player_windows::any_open",
    ),
    (
        "playback/player_windows.rs",
        "root::player_windows::command",
    ),
    (
        "playback/player_windows.rs",
        "root::player_windows::is_audible",
    ),
    (
        "playback/player_windows.rs",
        "root::player_windows::is_playing_channel",
    ),
    (
        "playback/player_windows.rs",
        "root::player_windows::is_playing_channel_untracked",
    ),
    (
        "playback/player_windows.rs",
        "root::player_windows::on_surface",
    ),
    (
        "playback/player_windows.rs",
        "root::player_windows::on_surface_untracked",
    ),
    (
        "playback/player_windows.rs",
        "root::player_windows::session_count",
    ),
    (
        "playback/player_windows.rs",
        "root::player_windows::sessions",
    ),
    (
        "playback/player_windows.rs",
        "root::player_windows::sessions_untracked",
    ),
    ("playback/player_windows.rs", "root::shared::data_version"),
    ("playback/player_windows.rs", "root::shared::guide_data"),
    ("playback/player_windows.rs", "root::shared::list_version"),
    (
        "playback/player_windows.rs",
        "stores::window::SecondaryStores",
    ),
    (
        "playback/rate_match.rs",
        "stores::rate_match::RateMatchStore",
    ),
    ("playback/seek.rs", "root::chrome::keys_shown"),
    ("playback/seek.rs", "root::panels::PanelCommand"),
    ("playback/seek.rs", "root::panels::command"),
    ("playback/seek.rs", "root::player::PlayerCommand"),
    ("playback/seek.rs", "root::player::command"),
    ("playback/seek.rs", "root::player::playback"),
    ("playback/seek.rs", "root::player::playback_untracked"),
    ("playback/seek.rs", "root::player::player"),
    ("playback/seek.rs", "root::player::playing"),
    ("playback/seek.rs", "root::player::playing_untracked"),
    ("playback/seek.rs", "root::player::seek_target"),
    ("playback/seek.rs", "root::player::seek_target_untracked"),
    ("playback/seek.rs", "root::player::try_player"),
    ("playback/seek.rs", "root::shared::now_ms"),
    (
        "playback/touch_zap.rs",
        "root::chooser::is_any_open_untracked",
    ),
    ("playback/touch_zap.rs", "root::chrome::ChromeCommand"),
    ("playback/touch_zap.rs", "root::chrome::apply"),
    ("playback/touch_zap.rs", "root::chrome::mode"),
    ("playback/touch_zap.rs", "root::guide::facts"),
    ("playback/touch_zap.rs", "root::guide::focus_now"),
    ("playback/touch_zap.rs", "root::menu::close_description"),
    (
        "playback/touch_zap.rs",
        "root::menu::is_description_open_untracked",
    ),
    ("playback/touch_zap.rs", "root::panels::SwipePreview"),
    ("playback/touch_zap.rs", "root::panels::clear_swipe"),
    ("playback/touch_zap.rs", "root::panels::set_swipe"),
    ("playback/touch_zap.rs", "root::panels::show_playing"),
    ("playback/touch_zap.rs", "root::panels::swipe_preview"),
    ("playback/touch_zap.rs", "root::player::playback"),
    ("playback/touch_zap.rs", "root::player::playing"),
    ("playback/touch_zap.rs", "root::shared::guide_data"),
    ("playback/touch_zap.rs", "root::shared::theme"),
    ("playback/video.rs", "root::channels_list::preview_rect"),
    ("playback/video.rs", "root::chrome::mode"),
    ("playback/video.rs", "root::media::delay_ms"),
    ("playback/video.rs", "root::media::is_local_muted"),
    ("playback/video.rs", "root::media::volume_level"),
    ("playback/video.rs", "root::player::PlayerCommand"),
    ("playback/video.rs", "root::player::command"),
    ("playback/video.rs", "root::player::paused"),
    ("playback/video.rs", "root::player::player"),
    ("playback/video.rs", "root::player::playing"),
    ("playback/video.rs", "root::player::try_player"),
    ("playback/video.rs", "root::player_windows::on_surface"),
    ("playback/video.rs", "root::rate_match::pacing"),
    ("playback/video.rs", "root::shared::picture_for_channel"),
    ("root/backup.rs", "stores::backup::BackupStore"),
    ("root/backup.rs", "stores::backup::Pickers"),
    ("root/backup.rs", "stores::backup::test_pickers_override"),
    ("root/backup.rs", "stores::window::WindowStores"),
    ("root/backup.rs", "stores::window::WindowStores.backup"),
    ("root/cast.rs", "root::chooser::close"),
    ("root/cast.rs", "root::chooser::close_if_cast_or_airplay"),
    ("root/cast.rs", "root::chooser::close_if_cast_or_ended"),
    ("root/cast.rs", "root::chooser::open"),
    ("root/cast.rs", "root::chooser::open_kind_untracked"),
    ("root/cast.rs", "root::chooser::show_receivers"),
    ("root/cast.rs", "root::live_tune::cast_end"),
    ("root/cast.rs", "root::live_tune::cast_remote_active"),
    ("root/cast.rs", "root::live_tune::cast_set_paused"),
    ("root/cast.rs", "root::live_tune::cast_stop_local"),
    ("root/cast.rs", "root::live_tune::live_target"),
    ("root/cast.rs", "root::multiview::is_open"),
    ("root/cast.rs", "root::pip::in_window"),
    ("root/cast.rs", "root::player::facts"),
    ("root/cast.rs", "root::player::paused"),
    ("root/cast.rs", "root::player::paused_untracked"),
    ("root/cast.rs", "root::player::surface"),
    ("root/cast.rs", "stores::cast::CastChooserAction"),
    ("root/cast.rs", "stores::cast::CastHooks"),
    ("root/cast.rs", "stores::cast::CastStore"),
    ("root/cast.rs", "stores::cast::PairingAction"),
    ("root/cast.rs", "stores::window::WindowStores"),
    ("root/cast.rs", "stores::window::WindowStores.cast"),
    ("root/channels_list.rs", "root::chrome::mode"),
    ("root/channels_list.rs", "root::guide::focus_now"),
    ("root/channels_list.rs", "root::guide::list_channel"),
    ("root/channels_list.rs", "root::guide::list_entry"),
    ("root/channels_list.rs", "root::guide::list_len"),
    ("root/channels_list.rs", "root::guide::list_rc"),
    ("root/channels_list.rs", "root::guide::list_rc_untracked"),
    ("root/channels_list.rs", "root::panels::PanelCommand"),
    ("root/channels_list.rs", "root::panels::command"),
    ("root/channels_list.rs", "root::player::PlayerCommand"),
    ("root/channels_list.rs", "root::player::command"),
    ("root/channels_list.rs", "root::player::playing"),
    ("root/channels_list.rs", "root::player::playing_untracked"),
    ("root/channels_list.rs", "root::shared::data_version"),
    (
        "root/channels_list.rs",
        "stores::channels_list::ChannelRowFact",
    ),
    (
        "root/channels_list.rs",
        "stores::channels_list::ChannelsListHooks",
    ),
    (
        "root/channels_list.rs",
        "stores::channels_list::ChannelsListPort",
    ),
    (
        "root/channels_list.rs",
        "stores::channels_list::ChannelsListStore",
    ),
    (
        "root/channels_list.rs",
        "stores::channels_list::PreviewInfoFact",
    ),
    ("root/channels_list.rs", "stores::window::WindowStores"),
    (
        "root/channels_list.rs",
        "stores::window::WindowStores.channels_list",
    ),
    ("root/chooser.rs", "root::cast::destination_selected"),
    ("root/chooser.rs", "root::cast::is_busy"),
    ("root/chooser.rs", "root::cast::play_here"),
    ("root/chooser.rs", "root::cast::select"),
    ("root/chooser.rs", "root::guide::facts"),
    ("root/chooser.rs", "root::guide::focus_now_untracked"),
    ("root/chooser.rs", "root::live_tune::cast_end"),
    ("root/chooser.rs", "root::live_tune::play_recent"),
    ("root/chooser.rs", "root::media::audible_volume"),
    ("root/chooser.rs", "root::media::delay_ms_untracked"),
    ("root/chooser.rs", "root::media::set_delay_ms"),
    ("root/chooser.rs", "root::media::set_sleep"),
    ("root/chooser.rs", "root::media::set_volume"),
    ("root/chooser.rs", "root::media::sleep_minutes_untracked"),
    ("root/chooser.rs", "root::player::facts"),
    ("root/chooser.rs", "root::player::playing_untracked"),
    ("root/chooser.rs", "root::player::try_player"),
    ("root/chooser.rs", "root::shared::SharedCommand"),
    ("root/chooser.rs", "root::shared::apply"),
    (
        "root/chooser.rs",
        "root::shared::picture_for_channel_untracked",
    ),
    ("root/chooser.rs", "stores::chooser::CastAction"),
    ("root/chooser.rs", "stores::chooser::CastQuery"),
    ("root/chooser.rs", "stores::chooser::ChooserHooks"),
    ("root/chooser.rs", "stores::chooser::ChooserStore"),
    ("root/chooser.rs", "stores::window::WindowStores"),
    ("root/chooser.rs", "stores::window::WindowStores.chooser"),
    ("root/chrome.rs", "root::guide::GuideCommand"),
    ("root/chrome.rs", "root::guide::command"),
    ("root/chrome.rs", "root::player::PlayerCommand"),
    ("root/chrome.rs", "root::player::command"),
    ("root/chrome.rs", "root::shared::theme_facts"),
    ("root/chrome.rs", "stores::chrome::ChromeCommand"),
    ("root/chrome.rs", "stores::chrome::ChromeStore"),
    ("root/chrome.rs", "stores::window::WindowStores"),
    ("root/chrome.rs", "stores::window::WindowStores.chrome"),
    ("root/epg_sources.rs", "stores::window::WindowStores"),
    (
        "root/epg_sources.rs",
        "stores::window::WindowStores.epg_sources",
    ),
    (
        "root/external_player.rs",
        "stores::external_player::ActiveExternal",
    ),
    (
        "root/external_player.rs",
        "stores::external_player::ExternalPlayerStore",
    ),
    (
        "root/external_player.rs",
        "stores::external_player::ExternalTransport",
    ),
    ("root/external_player.rs", "stores::window::WindowStores"),
    (
        "root/external_player.rs",
        "stores::window::WindowStores.external_player",
    ),
    ("root/favorites_editor.rs", "root::guide::list_rc_untracked"),
    ("root/favorites_editor.rs", "root::shared::with_favorites"),
    (
        "root/favorites_editor.rs",
        "stores::favorites_editor::FavoritesEditorHooks",
    ),
    (
        "root/favorites_editor.rs",
        "stores::favorites_editor::FavoritesEditorStore",
    ),
    ("root/favorites_editor.rs", "stores::window::WindowStores"),
    (
        "root/favorites_editor.rs",
        "stores::window::WindowStores.favorites_editor",
    ),
    ("root/guide.rs", "stores::guide::FocusStep"),
    ("root/guide.rs", "stores::guide::GuideCommand"),
    ("root/guide.rs", "stores::guide::GuideFacts"),
    ("root/guide.rs", "stores::guide::GuideStore"),
    ("root/guide.rs", "stores::window::WindowStores"),
    ("root/guide.rs", "stores::window::WindowStores.guide"),
    ("root/live_tune.rs", "root::cast::change"),
    ("root/live_tune.rs", "root::cast::is_busy"),
    ("root/live_tune.rs", "root::cast::local_blocked"),
    ("root/live_tune.rs", "root::chrome::ChromeCommand"),
    ("root/live_tune.rs", "root::chrome::apply"),
    ("root/live_tune.rs", "root::guide::GuideCommand"),
    ("root/live_tune.rs", "root::guide::command"),
    ("root/live_tune.rs", "root::guide::focus"),
    ("root/live_tune.rs", "root::guide::list_rc_untracked"),
    ("root/live_tune.rs", "root::menu::open_description"),
    ("root/live_tune.rs", "root::panels::PanelCommand"),
    ("root/live_tune.rs", "root::panels::command"),
    ("root/live_tune.rs", "root::panels::show_playing"),
    ("root/live_tune.rs", "root::player::PlayerCommand"),
    ("root/live_tune.rs", "root::player::command"),
    ("root/live_tune.rs", "root::player::facts"),
    ("root/live_tune.rs", "root::player::playback"),
    ("root/live_tune.rs", "root::player::playing"),
    ("root/live_tune.rs", "root::player::playing_untracked"),
    ("root/live_tune.rs", "root::player::surface"),
    ("root/live_tune.rs", "root::player::try_player"),
    ("root/live_tune.rs", "root::recordings::remember"),
    ("root/live_tune.rs", "root::shared::library_shown_untracked"),
    ("root/live_tune.rs", "stores::window::WindowStores"),
    ("root/live_tune.rs", "stores::window::WindowStores.parental"),
    ("root/live_tune.rs", "stores::window::WindowStores.vod"),
    ("root/media.rs", "root::cast::volume"),
    ("root/media.rs", "root::player_windows::WindowCommand"),
    ("root/media.rs", "root::player_windows::audible"),
    ("root/media.rs", "root::player_windows::command"),
    ("root/media.rs", "stores::media::MediaHooks"),
    ("root/media.rs", "stores::media::MediaPort"),
    ("root/media.rs", "stores::media::MediaStore"),
    ("root/media.rs", "stores::window::WindowStores"),
    ("root/media.rs", "stores::window::WindowStores.media"),
    ("root/menu.rs", "root::chrome::mode_untracked"),
    ("root/menu.rs", "root::guide::focus"),
    ("root/menu.rs", "root::guide::focus_now"),
    ("root/menu.rs", "root::guide::list_rc"),
    ("root/menu.rs", "root::live_tune::live_target"),
    ("root/menu.rs", "root::multiview::subscribe"),
    ("root/menu.rs", "root::organization::open"),
    ("root/menu.rs", "root::organization::open_context_reorder"),
    ("root/menu.rs", "root::organization::open_group_reorder"),
    ("root/menu.rs", "root::organization::open_mode"),
    ("root/menu.rs", "root::organization::open_playlist_reorder"),
    ("root/menu.rs", "root::organization::open_sort"),
    ("root/menu.rs", "root::organization::rename_group"),
    ("root/menu.rs", "root::organization::set_block"),
    ("root/menu.rs", "root::player::playing_untracked"),
    ("root/menu.rs", "root::player_windows::subscribe"),
    ("root/menu.rs", "root::playlists::open_only"),
    ("root/menu.rs", "root::recordings::channel_menu_action"),
    ("root/menu.rs", "root::recordings::details_can_record"),
    ("root/menu.rs", "root::recordings::perform_channel_action"),
    ("root/menu.rs", "root::recordings::record_details"),
    ("root/menu.rs", "root::recordings::record_origin"),
    ("root/menu.rs", "root::recordings::remember"),
    ("root/menu.rs", "root::recordings::subscribe"),
    ("root/menu.rs", "root::search::open"),
    ("root/menu.rs", "root::settings_screen::open"),
    ("root/menu.rs", "root::shared::favorites_contains"),
    ("root/menu.rs", "root::shared::guide_data"),
    ("root/menu.rs", "root::shared::library_shown_untracked"),
    ("root/menu.rs", "root::shared::library_version"),
    ("root/menu.rs", "root::shared::settings_version"),
    ("root/menu.rs", "root::shared::with_favorites"),
    ("root/menu.rs", "stores::menu::MenuHooks"),
    ("root/menu.rs", "stores::menu::MenuOrgAction"),
    ("root/menu.rs", "stores::menu::MenuRecordingAction"),
    ("root/menu.rs", "stores::menu::MenuStore"),
    ("root/menu.rs", "stores::window::WindowStores"),
    ("root/menu.rs", "stores::window::WindowStores.custom_groups"),
    (
        "root/menu.rs",
        "stores::window::WindowStores.favorites_editor",
    ),
    ("root/menu.rs", "stores::window::WindowStores.guide_assign"),
    ("root/menu.rs", "stores::window::WindowStores.menu"),
    ("root/menu.rs", "stores::window::WindowStores.parental"),
    ("root/multiview.rs", "stores::multiview::MultiviewCommand"),
    ("root/multiview.rs", "stores::multiview::MultiviewStep"),
    ("root/multiview.rs", "stores::multiview::MultiviewStore"),
    ("root/multiview.rs", "stores::multiview::PickerCommand"),
    ("root/multiview.rs", "stores::multiview::RetainResult"),
    ("root/multiview.rs", "stores::multiview::State"),
    ("root/multiview.rs", "stores::multiview::StepResult"),
    ("root/multiview.rs", "stores::window::WindowStores"),
    (
        "root/multiview.rs",
        "stores::window::WindowStores.multiview",
    ),
    ("root/organization.rs", "root::channels_list::close"),
    ("root/organization.rs", "root::chrome::ChromeCommand"),
    ("root/organization.rs", "root::chrome::apply"),
    ("root/organization.rs", "root::chrome::mode_untracked"),
    ("root/organization.rs", "root::guide::GuideCommand"),
    ("root/organization.rs", "root::guide::command"),
    ("root/organization.rs", "root::guide::focus_now_untracked"),
    ("root/organization.rs", "root::guide::focus_untracked"),
    ("root/organization.rs", "root::guide::list_rc"),
    ("root/organization.rs", "root::live_tune::live_target"),
    ("root/organization.rs", "root::panels::PanelCommand"),
    ("root/organization.rs", "root::panels::command"),
    ("root/organization.rs", "root::settings_screen::close"),
    ("root/organization.rs", "root::settings_screen::is_open"),
    ("root/organization.rs", "root::shared::data_version"),
    ("root/organization.rs", "root::shared::guide_data"),
    (
        "root/organization.rs",
        "stores::organization::OrganizationHooks",
    ),
    (
        "root/organization.rs",
        "stores::organization::OrganizationStore",
    ),
    (
        "root/organization.rs",
        "stores::organization::is_contents_hidden",
    ),
    ("root/organization.rs", "stores::window::WindowStores"),
    (
        "root/organization.rs",
        "stores::window::WindowStores.organization",
    ),
    ("root/panels.rs", "root::player::playback_untracked"),
    ("root/panels.rs", "stores::panels::PanelCommand"),
    ("root/panels.rs", "stores::panels::PanelsPort"),
    ("root/panels.rs", "stores::panels::PanelsStore"),
    ("root/panels.rs", "stores::panels::SwipePreview"),
    ("root/panels.rs", "stores::window::WindowStores"),
    ("root/panels.rs", "stores::window::WindowStores.panels"),
    ("root/pip.rs", "stores::pip::PipStore"),
    ("root/pip.rs", "stores::window::WindowStores"),
    ("root/pip.rs", "stores::window::WindowStores.pip"),
    ("root/play_bar.rs", "stores::play_bar::PlayBarCommand"),
    ("root/play_bar.rs", "stores::play_bar::PlayBarPort"),
    ("root/play_bar.rs", "stores::play_bar::PlayBarStore"),
    ("root/play_bar.rs", "stores::window::WindowStores"),
    ("root/play_bar.rs", "stores::window::WindowStores.play_bar"),
    ("root/player.rs", "stores::player::PlaybackFacts"),
    ("root/player.rs", "stores::player::PlayerCommand"),
    ("root/player.rs", "stores::player::PlayerStore"),
    ("root/player.rs", "stores::player::SurfaceHandles"),
    ("root/player.rs", "stores::window::WindowStores"),
    ("root/player.rs", "stores::window::WindowStores.player"),
    (
        "root/player_windows.rs",
        "stores::player_windows::PlayerWindowsStore",
    ),
    (
        "root/player_windows.rs",
        "stores::player_windows::WindowCommand",
    ),
    ("root/player_windows.rs", "stores::window::WindowStores"),
    (
        "root/player_windows.rs",
        "stores::window::WindowStores.player_windows",
    ),
    ("root/playlists.rs", "root::chrome::keys_shown"),
    ("root/playlists.rs", "stores::window::WindowStores"),
    (
        "root/playlists.rs",
        "stores::window::WindowStores.playlists",
    ),
    ("root/rate_match.rs", "root::chrome::exit_deadline"),
    ("root/rate_match.rs", "root::chrome::mode"),
    ("root/rate_match.rs", "root::panels::shown"),
    ("root/rate_match.rs", "root::player::playback"),
    ("root/rate_match.rs", "root::player::try_player"),
    ("root/rate_match.rs", "stores::rate_match::RateMatchPort"),
    ("root/rate_match.rs", "stores::rate_match::RateMatchStore"),
    ("root/rate_match.rs", "stores::window::WindowStores"),
    (
        "root/rate_match.rs",
        "stores::window::WindowStores.rate_match",
    ),
    ("root/recordings.rs", "root::chrome::ChromeCommand"),
    ("root/recordings.rs", "root::chrome::apply"),
    ("root/recordings.rs", "root::chrome::mode_untracked"),
    ("root/recordings.rs", "root::guide::focus_untracked"),
    ("root/recordings.rs", "root::menu::close_description"),
    ("root/recordings.rs", "root::player::playback"),
    ("root/recordings.rs", "root::player::player"),
    ("root/recordings.rs", "root::player::playing"),
    ("root/recordings.rs", "root::player::surface"),
    ("root/recordings.rs", "stores::recordings::RecordingsHooks"),
    ("root/recordings.rs", "stores::recordings::RecordingsStore"),
    ("root/recordings.rs", "stores::window::WindowStores"),
    (
        "root/recordings.rs",
        "stores::window::WindowStores.recordings",
    ),
    (
        "root/remote_editor.rs",
        "stores::remote_editor::RemoteEditorStore",
    ),
    ("root/remote_editor.rs", "stores::window::WindowStores"),
    (
        "root/remote_editor.rs",
        "stores::window::WindowStores.remote_editor",
    ),
    ("root/search.rs", "root::chrome::ChromeCommand"),
    ("root/search.rs", "root::chrome::apply"),
    ("root/search.rs", "root::chrome::mode_untracked"),
    ("root/search.rs", "root::guide::focus_now"),
    ("root/search.rs", "root::menu::open_description"),
    ("root/search.rs", "root::panels::show_playing"),
    ("root/search.rs", "root::player::playing"),
    ("root/search.rs", "root::shared::data_version"),
    ("root/search.rs", "root::shared::favorites"),
    ("root/search.rs", "stores::ports::BoxFuture"),
    ("root/search.rs", "stores::search::SearchHooks"),
    ("root/search.rs", "stores::search::SearchStore"),
    ("root/search.rs", "stores::window::WindowStores"),
    ("root/search.rs", "stores::window::WindowStores.search"),
    ("root/settings_screen.rs", "root::backup::export"),
    ("root/settings_screen.rs", "root::backup::pickers"),
    ("root/settings_screen.rs", "root::backup::probe_pickers"),
    ("root/settings_screen.rs", "root::backup::request_restore"),
    ("root/settings_screen.rs", "root::cast::airplay_ports"),
    ("root/settings_screen.rs", "root::cast::show_airplay_setup"),
    ("root/settings_screen.rs", "root::pip::supported"),
    ("root/settings_screen.rs", "root::player::player"),
    ("root/settings_screen.rs", "root::playlists::hint"),
    ("root/settings_screen.rs", "root::playlists::open_only"),
    ("root/settings_screen.rs", "root::playlists::summary"),
    ("root/settings_screen.rs", "root::playlists::task_open"),
    ("root/settings_screen.rs", "root::remote_editor::open"),
    ("root/settings_screen.rs", "root::search::clear_history"),
    ("root/settings_screen.rs", "root::shared::data_version"),
    ("root/settings_screen.rs", "root::shared::library_version"),
    ("root/settings_screen.rs", "root::shared::settings_version"),
    ("root/settings_screen.rs", "root::updates::open"),
    (
        "root/settings_screen.rs",
        "stores::settings_screen::BackupCommand",
    ),
    (
        "root/settings_screen.rs",
        "stores::settings_screen::SettingsHooks",
    ),
    (
        "root/settings_screen.rs",
        "stores::settings_screen::SettingsPlaylistAction",
    ),
    (
        "root/settings_screen.rs",
        "stores::settings_screen::SettingsStore",
    ),
    ("root/settings_screen.rs", "stores::window::WindowStores"),
    (
        "root/settings_screen.rs",
        "stores::window::WindowStores.parental",
    ),
    (
        "root/settings_screen.rs",
        "stores::window::WindowStores.settings",
    ),
    ("root/shared.rs", "stores::shared::SharedCommand"),
    ("root/shared.rs", "stores::shared::SharedStore"),
    ("root/shared.rs", "stores::window::WindowStores"),
    ("root/shared.rs", "stores::window::WindowStores.shared"),
    ("root/updates.rs", "root::chrome::back_controls"),
    ("root/updates.rs", "stores::updates::UpdatesHooks"),
    ("root/updates.rs", "stores::updates::UpdatesStore"),
    ("root/updates.rs", "stores::window::WindowStores"),
    ("root/updates.rs", "stores::window::WindowStores.updates"),
    ("root/vod.rs", "root::chrome::ChromeCommand"),
    ("root/vod.rs", "root::chrome::apply"),
    ("root/vod.rs", "root::chrome::mode_untracked"),
    ("root/vod.rs", "root::player::player"),
    ("root/vod.rs", "root::shared::library_activity"),
    ("root/vod.rs", "root::shared::library_version"),
    ("root/vod.rs", "stores::vod::Watched"),
    ("root/vod.rs", "stores::window::WindowStores"),
    ("root/vod.rs", "stores::window::WindowStores.vod"),
    ("root/wizard.rs", "stores::window::WindowStores"),
    ("root/wizard.rs", "stores::window::WindowStores.wizard"),
    ("screens/airplay.rs", "stores::cast::AirPlayEvent"),
    ("screens/airplay.rs", "stores::cast::CastStore"),
    ("screens/cast_pairing.rs", "stores::cast::CastStore"),
    ("screens/cast_pairing.rs", "stores::cast::FirewallKind"),
    ("screens/cast_pairing.rs", "stores::cast::PairingAction"),
    (
        "screens/cast_pairing.rs",
        "stores::cast::firewall_commands_for",
    ),
    ("screens/cast_pairing.rs", "stores::cast::firewall_source"),
    (
        "screens/channels_view.rs",
        "stores::channels_list::ChannelsListStore",
    ),
    (
        "screens/parental_view.rs",
        "stores::parental::ManageRowFact",
    ),
    (
        "screens/parental_view.rs",
        "stores::parental::ParentalStore",
    ),
    (
        "screens/parental_view.rs",
        "stores::parental::PromptHeading",
    ),
    ("screens/parental_view.rs", "stores::parental::StatusFact"),
    (
        "screens/recordings_view.rs",
        "stores::recordings::RecordingAction",
    ),
    (
        "screens/recordings_view.rs",
        "stores::recordings::RecordingsStore",
    ),
    ("screens/search_view.rs", "stores::search::LIMIT"),
    ("screens/search_view.rs", "stores::search::ProgramSearch"),
    ("screens/search_view.rs", "stores::search::SearchStore"),
    (
        "screens/settings_view/editors.rs",
        "stores::settings_screen::EditorAction",
    ),
    (
        "screens/settings_view/editors.rs",
        "stores::settings_screen::EditorKind",
    ),
    (
        "screens/settings_view/editors.rs",
        "stores::settings_screen::SettingsStore",
    ),
    (
        "screens/settings_view/view.rs",
        "stores::settings_screen::SettingsRowKind",
    ),
    (
        "screens/settings_view/view.rs",
        "stores::settings_screen::SettingsRowView",
    ),
    (
        "screens/settings_view/view.rs",
        "stores::settings_screen::SettingsStore",
    ),
    ("screens/updates_view.rs", "stores::updates::PendingPrompt"),
    ("screens/updates_view.rs", "stores::updates::UpdatesStore"),
    ("screens/vod_view.rs", "stores::vod::VodMessage"),
    ("screens/vod_view.rs", "stores::vod::VodStatusFact"),
    ("screens/vod_view.rs", "stores::vod::VodStore"),
    ("screens/vod_view/browser.rs", "stores::vod::VodStore"),
    ("screens/vod_view/empty.rs", "stores::vod::VodStore"),
    ("shell/app.rs", "root::cast::airplay_picker"),
    ("shell/app.rs", "root::cast::hooks"),
    (
        "shell/app.rs",
        "root::channels_list::build_channels_list_store",
    ),
    ("shell/app.rs", "root::channels_list::close"),
    ("shell/app.rs", "root::channels_list::is_open"),
    ("shell/app.rs", "root::chooser::build_chooser_store"),
    ("shell/app.rs", "root::chrome::ChromeCommand"),
    ("shell/app.rs", "root::chrome::apply"),
    ("shell/app.rs", "root::chrome::build_chrome_store"),
    ("shell/app.rs", "root::chrome::input_untracked"),
    ("shell/app.rs", "root::chrome::keys_shown"),
    ("shell/app.rs", "root::chrome::kit"),
    ("shell/app.rs", "root::chrome::mode"),
    ("shell/app.rs", "root::chrome::mode_untracked"),
    ("shell/app.rs", "root::chrome::pointer_down"),
    ("shell/app.rs", "root::chrome::pointer_input"),
    ("shell/app.rs", "root::chrome::touched"),
    (
        "shell/app.rs",
        "root::external_player::build_external_player_store",
    ),
    (
        "shell/app.rs",
        "root::favorites_editor::build_favorites_editor_store",
    ),
    ("shell/app.rs", "root::guide::build_guide_store"),
    ("shell/app.rs", "root::guide::build_secondary_guide_store"),
    ("shell/app.rs", "root::guide::focus"),
    ("shell/app.rs", "root::guide::focus_channel"),
    ("shell/app.rs", "root::guide::list_rc_untracked"),
    ("shell/app.rs", "root::guide::visible_rows_untracked"),
    ("shell/app.rs", "root::live_tune::LiveTuneEpoch"),
    ("shell/app.rs", "root::live_tune::enforce"),
    ("shell/app.rs", "root::media::build_media_store"),
    ("shell/app.rs", "root::menu::bind"),
    ("shell/app.rs", "root::menu::build_menu_store"),
    ("shell/app.rs", "root::multiview::build_multiview_store"),
    (
        "shell/app.rs",
        "root::organization::group_column_order_open",
    ),
    ("shell/app.rs", "root::organization::guide_order_accessible"),
    ("shell/app.rs", "root::organization::guide_order_open"),
    ("shell/app.rs", "root::organization::hooks"),
    ("shell/app.rs", "root::organization::inline_layout"),
    ("shell/app.rs", "root::organization::is_open"),
    ("shell/app.rs", "root::panels::PanelCommand"),
    ("shell/app.rs", "root::panels::build_panels_store"),
    ("shell/app.rs", "root::panels::command"),
    ("shell/app.rs", "root::panels::shown"),
    ("shell/app.rs", "root::pip::build_pip_store"),
    ("shell/app.rs", "root::play_bar::build_play_bar_store"),
    ("shell/app.rs", "root::player::build_player_store"),
    ("shell/app.rs", "root::player::build_secondary_player_store"),
    ("shell/app.rs", "root::player::playing"),
    ("shell/app.rs", "root::player::surface"),
    (
        "shell/app.rs",
        "root::player_windows::build_player_windows_store",
    ),
    ("shell/app.rs", "root::rate_match::bind"),
    ("shell/app.rs", "root::rate_match::build_rate_match_store"),
    ("shell/app.rs", "root::recordings::hooks"),
    ("shell/app.rs", "root::recordings::open"),
    (
        "shell/app.rs",
        "root::remote_editor::build_remote_editor_store",
    ),
    ("shell/app.rs", "root::search::hooks"),
    (
        "shell/app.rs",
        "root::settings_screen::accessibility_covered",
    ),
    (
        "shell/app.rs",
        "root::settings_screen::build_settings_store",
    ),
    ("shell/app.rs", "root::settings_screen::close"),
    ("shell/app.rs", "root::settings_screen::is_open"),
    ("shell/app.rs", "root::shared::build_shared_store"),
    ("shell/app.rs", "root::shared::data_version"),
    ("shell/app.rs", "root::shared::library_version"),
    ("shell/app.rs", "root::shared::now_ms"),
    ("shell/app.rs", "root::shared::share_from"),
    ("shell/app.rs", "root::shared::theme"),
    ("shell/app.rs", "root::updates::hooks"),
    ("shell/app.rs", "root::vod::source_vods"),
    ("shell/app.rs", "root::vod::where_watched"),
    ("shell/app.rs", "root::wizard::open_add"),
    ("shell/app.rs", "stores::backup::BackupHooks"),
    ("shell/app.rs", "stores::backup::BackupStore"),
    ("shell/app.rs", "stores::cast::CastStore"),
    ("shell/app.rs", "stores::cast::PairingAction"),
    ("shell/app.rs", "stores::channels_list::ChannelsListStore"),
    ("shell/app.rs", "stores::chooser::ChooserStore"),
    ("shell/app.rs", "stores::custom_groups::CustomGroupsHooks"),
    ("shell/app.rs", "stores::custom_groups::CustomGroupsStore"),
    ("shell/app.rs", "stores::epg_sources::EpgSourcesHooks"),
    ("shell/app.rs", "stores::epg_sources::EpgSourcesStore"),
    (
        "shell/app.rs",
        "stores::favorites_editor::FavoritesEditorStore",
    ),
    ("shell/app.rs", "stores::guide_assign::GuideAssignStore"),
    ("shell/app.rs", "stores::guide_inspect::GuideInspectHooks"),
    ("shell/app.rs", "stores::guide_inspect::GuideInspectStore"),
    ("shell/app.rs", "stores::guide_repair::GuideRepairHooks"),
    ("shell/app.rs", "stores::guide_repair::GuideRepairStore"),
    ("shell/app.rs", "stores::menu::MenuStore"),
    ("shell/app.rs", "stores::organization::OrganizationStore"),
    ("shell/app.rs", "stores::parental::ParentalHooks"),
    ("shell/app.rs", "stores::parental::ParentalStore"),
    ("shell/app.rs", "stores::playlists::LibrarySync"),
    ("shell/app.rs", "stores::playlists::PlaylistsHooks"),
    ("shell/app.rs", "stores::playlists::PlaylistsOrgRequest"),
    ("shell/app.rs", "stores::playlists::PlaylistsStore"),
    ("shell/app.rs", "stores::rate_match::RateMatchStore"),
    ("shell/app.rs", "stores::recordings::RecordingsStore"),
    ("shell/app.rs", "stores::remote_editor::RemoteEditorStore"),
    ("shell/app.rs", "stores::search::SearchRegistry"),
    ("shell/app.rs", "stores::search::SearchStore"),
    ("shell/app.rs", "stores::settings_screen::SettingsStore"),
    ("shell/app.rs", "stores::updates::UpdatesStore"),
    ("shell/app.rs", "stores::vod::VodHooks"),
    ("shell/app.rs", "stores::vod::VodStore"),
    ("shell/app.rs", "stores::window::SecondaryStores"),
    ("shell/app.rs", "stores::window::WindowStores"),
    ("shell/app.rs", "stores::window::WindowStores.guide_repair"),
    ("shell/app.rs", "stores::window::WindowStores.parental"),
    (
        "shell/app.rs",
        "stores::window::WindowStores.player_windows",
    ),
    ("shell/app.rs", "stores::window::WindowStores.playlists"),
    ("shell/app.rs", "stores::window::WindowStores.search"),
    ("shell/app.rs", "stores::window::WindowStores.wizard"),
    ("shell/app.rs", "stores::wizard::WizardHooks"),
    ("shell/app.rs", "stores::wizard::WizardStore"),
    ("shell/back.rs", "root::cast::close_pairing"),
    ("shell/back.rs", "root::channels_list::back"),
    ("shell/back.rs", "root::channels_list::is_open"),
    ("shell/back.rs", "root::chooser::ask_to_leave"),
    ("shell/back.rs", "root::chooser::close"),
    ("shell/back.rs", "root::chooser::is_any_open"),
    ("shell/back.rs", "root::chrome::ChromeCommand"),
    ("shell/back.rs", "root::chrome::apply"),
    ("shell/back.rs", "root::chrome::back_guard_armed_reactive"),
    ("shell/back.rs", "root::chrome::mode"),
    ("shell/back.rs", "root::guide::focus"),
    ("shell/back.rs", "root::guide::focus_pane"),
    ("shell/back.rs", "root::menu::back"),
    ("shell/back.rs", "root::menu::is_description_open"),
    ("shell/back.rs", "root::menu::is_menu_open"),
    ("shell/back.rs", "root::panels::PanelCommand"),
    ("shell/back.rs", "root::panels::channel_number_active"),
    ("shell/back.rs", "root::panels::command"),
    ("shell/back.rs", "root::panels::shown"),
    ("shell/back.rs", "root::panels::take_channel_number"),
    ("shell/back.rs", "root::play_bar::hide"),
    ("shell/back.rs", "root::player::PlayerCommand"),
    ("shell/back.rs", "root::player::command"),
    ("shell/back.rs", "root::player::player"),
    ("shell/back.rs", "root::player::playing"),
    ("shell/back.rs", "root::player::playing_untracked"),
    ("shell/back.rs", "root::player::surface"),
    ("shell/back.rs", "root::rate_match::back"),
    ("shell/back.rs", "root::rate_match::back_from_prompt"),
    ("shell/back.rs", "root::recordings::open"),
    ("shell/back.rs", "root::search::apply"),
    ("shell/back.rs", "root::settings_screen::back"),
    ("shell/back.rs", "root::updates::back"),
    ("shell/back.rs", "root::updates::dismiss_notice"),
    ("shell/back.rs", "root::vod::return_from_player"),
    ("shell/back.rs", "stores::window::WindowStores"),
    ("shell/back.rs", "stores::window::WindowStores.backup"),
    (
        "shell/back.rs",
        "stores::window::WindowStores.custom_groups",
    ),
    ("shell/back.rs", "stores::window::WindowStores.epg_sources"),
    (
        "shell/back.rs",
        "stores::window::WindowStores.favorites_editor",
    ),
    ("shell/back.rs", "stores::window::WindowStores.guide_assign"),
    (
        "shell/back.rs",
        "stores::window::WindowStores.guide_inspect",
    ),
    ("shell/back.rs", "stores::window::WindowStores.guide_repair"),
    ("shell/back.rs", "stores::window::WindowStores.organization"),
    ("shell/back.rs", "stores::window::WindowStores.parental"),
    ("shell/back.rs", "stores::window::WindowStores.playlists"),
    ("shell/back.rs", "stores::window::WindowStores.recordings"),
    (
        "shell/back.rs",
        "stores::window::WindowStores.remote_editor",
    ),
    ("shell/back.rs", "stores::window::WindowStores.vod"),
    ("shell/back.rs", "stores::window::WindowStores.wizard"),
    ("shell/chooser.rs", "stores::chooser::ChooserStore"),
    ("shell/desktop.rs", "root::settings_screen::open"),
    ("shell/desktop.rs", "stores::window::WindowStores"),
    ("shell/desktop.rs", "stores::window::WindowStores.parental"),
    (
        "shell/desktop/quit_confirm.rs",
        "root::chrome::ChromeCommand",
    ),
    ("shell/desktop/quit_confirm.rs", "root::chrome::apply"),
    ("shell/desktop/quit_confirm.rs", "root::chrome::kit"),
    (
        "shell/desktop/quit_confirm.rs",
        "root::chrome::quit_confirm",
    ),
    (
        "shell/desktop/quit_confirm.rs",
        "root::chrome::quit_confirm_untracked",
    ),
    ("shell/desktop/quit_confirm.rs", "root::chrome::touch_hook"),
    ("shell/exit_confirmation.rs", "root::chrome::ChromeCommand"),
    ("shell/exit_confirmation.rs", "root::chrome::apply"),
    ("shell/exit_confirmation.rs", "root::chrome::exit_deadline"),
    (
        "shell/exit_confirmation.rs",
        "root::chrome::exit_deadline_untracked",
    ),
    ("shell/exit_confirmation.rs", "root::shared::now_ms"),
    ("shell/input.rs", "root::channels_list::pane"),
    ("shell/input.rs", "root::chrome::ChromeCommand"),
    ("shell/input.rs", "root::chrome::apply"),
    ("shell/input.rs", "root::chrome::input"),
    ("shell/input.rs", "root::chrome::is_alive"),
    ("shell/input.rs", "root::chrome::mode"),
    ("shell/input.rs", "root::chrome::mode_untracked"),
    ("shell/input.rs", "root::chrome::stats"),
    ("shell/input.rs", "root::guide::GuideCommand"),
    ("shell/input.rs", "root::guide::command"),
    ("shell/input.rs", "root::guide::focus"),
    ("shell/input.rs", "root::guide::focus_pane"),
    ("shell/input.rs", "root::guide::focus_untracked"),
    ("shell/input.rs", "root::guide::visible_rows"),
    ("shell/input.rs", "root::media::step_volume"),
    ("shell/input.rs", "root::media::toggle_mute"),
    ("shell/input.rs", "root::menu::has_horizontal_stepper"),
    ("shell/input.rs", "root::menu::open_group_options"),
    ("shell/input.rs", "root::panels::PanelCommand"),
    ("shell/input.rs", "root::panels::captures_input"),
    ("shell/input.rs", "root::panels::command"),
    ("shell/input.rs", "root::panels::shown"),
    ("shell/input.rs", "root::panels::shown_untracked"),
    ("shell/input.rs", "root::panels::snapshot_untracked"),
    ("shell/input.rs", "root::play_bar::holding_untracked"),
    ("shell/input.rs", "root::player::PlayerCommand"),
    ("shell/input.rs", "root::player::command"),
    ("shell/input.rs", "root::player::surface"),
    ("shell/input.rs", "root::settings_screen::focused_playlist"),
    ("shell/input.rs", "root::shared::now_ms"),
    ("shell/input.rs", "root::shared::settings_version"),
    ("shell/input.rs", "stores::parental::Prompt"),
    ("shell/input.rs", "stores::window::WindowStores"),
    ("shell/input.rs", "stores::window::WindowStores.parental"),
    (
        "shell/input.rs",
        "stores::window::WindowStores.remote_editor",
    ),
    ("shell/input/back.rs", "root::chrome::ChromeCommand"),
    ("shell/input/back.rs", "root::chrome::apply"),
    ("shell/input/back.rs", "root::chrome::back_guard_armed"),
    ("shell/input/back.rs", "root::chrome::expire_back_guard"),
    ("shell/input/back.rs", "root::chrome::take_back_guard"),
    ("shell/input/back.rs", "root::shared::now_ms"),
    (
        "shell/input/guide_actions.rs",
        "root::chrome::ChromeCommand",
    ),
    ("shell/input/guide_actions.rs", "root::chrome::apply"),
    ("shell/input/guide_actions.rs", "root::chrome::mode"),
    ("shell/input/guide_actions.rs", "root::guide::GuideCommand"),
    ("shell/input/guide_actions.rs", "root::guide::command"),
    ("shell/input/guide_actions.rs", "root::guide::focus_pane"),
    (
        "shell/input/guide_actions.rs",
        "root::guide::focus_untracked",
    ),
    ("shell/input/guide_actions.rs", "root::guide::visible_rows"),
    ("shell/input/guide_actions.rs", "root::menu::open"),
    (
        "shell/input/guide_actions.rs",
        "root::menu::open_empty_group_settings",
    ),
    (
        "shell/input/guide_actions.rs",
        "root::menu::open_group_options",
    ),
    (
        "shell/input/guide_actions.rs",
        "root::menu::open_timeline_context",
    ),
    ("shell/input/guide_actions.rs", "root::player::playing"),
    ("shell/input/guide_actions.rs", "root::recordings::current"),
    ("shell/input/guide_actions.rs", "root::search::open"),
    (
        "shell/input/guide_actions.rs",
        "root::shared::library_shown_untracked",
    ),
    (
        "shell/input/guide_actions.rs",
        "stores::window::WindowStores",
    ),
    (
        "shell/input/guide_actions.rs",
        "stores::window::WindowStores.wizard",
    ),
    ("shell/input/modal_actions.rs", "root::cast::pairing_key"),
    ("shell/input/modal_actions.rs", "root::channels_list::key"),
    (
        "shell/input/modal_actions.rs",
        "root::menu::key_description",
    ),
    ("shell/input/modal_actions.rs", "root::menu::key_menu"),
    ("shell/input/modal_actions.rs", "root::rate_match::key"),
    ("shell/input/modal_actions.rs", "root::search::key"),
    ("shell/input/modal_actions.rs", "root::settings_screen::key"),
    ("shell/input/modal_actions.rs", "root::updates::key"),
    ("shell/input/modal_actions.rs", "root::updates::notice_key"),
    (
        "shell/input/modal_actions.rs",
        "stores::window::WindowStores",
    ),
    (
        "shell/input/modal_actions.rs",
        "stores::window::WindowStores.backup",
    ),
    (
        "shell/input/modal_actions.rs",
        "stores::window::WindowStores.chooser",
    ),
    (
        "shell/input/modal_actions.rs",
        "stores::window::WindowStores.custom_groups",
    ),
    (
        "shell/input/modal_actions.rs",
        "stores::window::WindowStores.epg_sources",
    ),
    (
        "shell/input/modal_actions.rs",
        "stores::window::WindowStores.favorites_editor",
    ),
    (
        "shell/input/modal_actions.rs",
        "stores::window::WindowStores.guide_assign",
    ),
    (
        "shell/input/modal_actions.rs",
        "stores::window::WindowStores.guide_inspect",
    ),
    (
        "shell/input/modal_actions.rs",
        "stores::window::WindowStores.guide_repair",
    ),
    (
        "shell/input/modal_actions.rs",
        "stores::window::WindowStores.organization",
    ),
    (
        "shell/input/modal_actions.rs",
        "stores::window::WindowStores.parental",
    ),
    (
        "shell/input/modal_actions.rs",
        "stores::window::WindowStores.playlists",
    ),
    (
        "shell/input/modal_actions.rs",
        "stores::window::WindowStores.recordings",
    ),
    (
        "shell/input/modal_actions.rs",
        "stores::window::WindowStores.remote_editor",
    ),
    (
        "shell/input/modal_actions.rs",
        "stores::window::WindowStores.vod",
    ),
    (
        "shell/input/modal_actions.rs",
        "stores::window::WindowStores.wizard",
    ),
    ("shell/input/number.rs", "root::chrome::ChromeCommand"),
    ("shell/input/number.rs", "root::chrome::apply"),
    ("shell/input/number.rs", "root::guide::list_rc_untracked"),
    ("shell/input/number.rs", "root::panels::backspace_digit"),
    (
        "shell/input/number.rs",
        "root::panels::channel_number_active",
    ),
    (
        "shell/input/number.rs",
        "root::panels::channel_number_digits",
    ),
    (
        "shell/input/number.rs",
        "root::panels::expire_channel_number",
    ),
    ("shell/input/number.rs", "root::panels::push_digit"),
    ("shell/input/number.rs", "root::panels::show_playing"),
    ("shell/input/number.rs", "root::panels::take_channel_number"),
    ("shell/input/number.rs", "root::player::surface"),
    ("shell/input/player_actions.rs", "root::cast::is_busy"),
    ("shell/input/player_actions.rs", "root::cast::is_remote"),
    (
        "shell/input/player_actions.rs",
        "root::chrome::ChromeCommand",
    ),
    ("shell/input/player_actions.rs", "root::chrome::apply"),
    ("shell/input/player_actions.rs", "root::chrome::mode"),
    ("shell/input/player_actions.rs", "root::guide::focus_pane"),
    ("shell/input/player_actions.rs", "root::player::playing"),
    ("shell/input/player_actions.rs", "root::player::surface"),
    ("shell/menu_view.rs", "stores::menu::MenuPanelView"),
    ("shell/menu_view.rs", "stores::menu::MenuStore"),
    ("shell/overlays.rs", "root::cast::pairing_open"),
    ("shell/overlays.rs", "root::channels_list::is_open"),
    ("shell/overlays.rs", "root::chooser::is_open"),
    (
        "shell/overlays.rs",
        "root::chrome::has_store_startup_failure",
    ),
    ("shell/overlays.rs", "root::menu::is_description_open"),
    ("shell/overlays.rs", "root::menu::is_menu_open"),
    ("shell/overlays.rs", "root::menu::is_playlist_popup_open"),
    ("shell/overlays.rs", "root::rate_match::prompt_open"),
    ("shell/overlays.rs", "root::search::is_open"),
    ("shell/overlays.rs", "root::settings_screen::is_open"),
    ("shell/overlays.rs", "root::updates::notice_open"),
    ("shell/overlays.rs", "root::updates::overlay_open"),
    ("shell/overlays.rs", "stores::window::WindowStores"),
    ("shell/overlays.rs", "stores::window::WindowStores.backup"),
    (
        "shell/overlays.rs",
        "stores::window::WindowStores.custom_groups",
    ),
    (
        "shell/overlays.rs",
        "stores::window::WindowStores.epg_sources",
    ),
    (
        "shell/overlays.rs",
        "stores::window::WindowStores.favorites_editor",
    ),
    (
        "shell/overlays.rs",
        "stores::window::WindowStores.guide_assign",
    ),
    (
        "shell/overlays.rs",
        "stores::window::WindowStores.guide_inspect",
    ),
    (
        "shell/overlays.rs",
        "stores::window::WindowStores.guide_repair",
    ),
    (
        "shell/overlays.rs",
        "stores::window::WindowStores.organization",
    ),
    ("shell/overlays.rs", "stores::window::WindowStores.parental"),
    (
        "shell/overlays.rs",
        "stores::window::WindowStores.playlists",
    ),
    (
        "shell/overlays.rs",
        "stores::window::WindowStores.recordings",
    ),
    (
        "shell/overlays.rs",
        "stores::window::WindowStores.remote_editor",
    ),
    ("shell/overlays.rs", "stores::window::WindowStores.vod"),
    ("shell/overlays.rs", "stores::window::WindowStores.wizard"),
    ("shell/ports.rs", "stores::ports::BoxFuture"),
    ("shell/ports.rs", "stores::ports::ClipboardPort"),
    ("shell/ports.rs", "stores::ports::KeyboardPort"),
    ("shell/ports.rs", "stores::ports::NoticePort"),
    ("shell/ports.rs", "stores::ports::StoreNotice"),
    ("shell/ports.rs", "stores::ports::TaskPort"),
    ("shell/ports/backup.rs", "stores::backup::BackupPort"),
    ("shell/ports/backup.rs", "stores::backup::BackupSession"),
    ("shell/ports/backup.rs", "stores::backup::ExportOutcome"),
    (
        "shell/ports/backup.rs",
        "stores::backup::PendingRestoreAction",
    ),
    ("shell/ports/backup.rs", "stores::backup::Pickers"),
    ("shell/ports/backup.rs", "stores::backup::SelectedBackup"),
    ("shell/ports/backup.rs", "stores::backup::StageOutcome"),
    (
        "shell/ports/backup.rs",
        "stores::backup::test_pickers_override",
    ),
    ("shell/ports/backup.rs", "stores::ports::BoxFuture"),
    ("shell/ports/cast.rs", "stores::cast::CastChannelPlan"),
    ("shell/ports/cast.rs", "stores::cast::CastPort"),
    ("shell/ports/cast.rs", "stores::cast::FirewallKind"),
    ("shell/ports/cast.rs", "stores::ports::BoxFuture"),
    ("shell/ports/chooser.rs", "stores::chooser::ChooserPort"),
    ("shell/ports/chooser.rs", "stores::chooser::HistoryItem"),
    ("shell/ports/chooser.rs", "stores::ports::BoxFuture"),
    (
        "shell/ports/custom_groups.rs",
        "stores::custom_groups::CustomGroupsPort",
    ),
    ("shell/ports/custom_groups.rs", "stores::ports::BoxFuture"),
    (
        "shell/ports/epg_sources.rs",
        "stores::epg_sources::EpgSourcesPort",
    ),
    (
        "shell/ports/epg_sources.rs",
        "stores::epg_sources::GuideStatusFact",
    ),
    ("shell/ports/epg_sources.rs", "stores::ports::BoxFuture"),
    (
        "shell/ports/favorites_editor.rs",
        "stores::favorites_editor::FavoritesEditorPort",
    ),
    (
        "shell/ports/guide_assign.rs",
        "stores::guide_assign::GuideAssignPort",
    ),
    (
        "shell/ports/guide_assign.rs",
        "stores::guide_assign::LoadedGuideData",
    ),
    (
        "shell/ports/guide_assign.rs",
        "stores::guide_assign::ResolvedChannel",
    ),
    ("shell/ports/guide_assign.rs", "stores::ports::BoxFuture"),
    (
        "shell/ports/guide_inspect.rs",
        "stores::guide_inspect::GuideInspectPort",
    ),
    (
        "shell/ports/guide_inspect.rs",
        "stores::guide_inspect::InspectProbeTarget",
    ),
    ("shell/ports/guide_inspect.rs", "stores::ports::BoxFuture"),
    (
        "shell/ports/guide_repair.rs",
        "stores::guide_repair::GuideRepairPort",
    ),
    ("shell/ports/guide_repair.rs", "stores::ports::BoxFuture"),
    ("shell/ports/menu.rs", "stores::menu::MenuPort"),
    ("shell/ports/menu.rs", "stores::ports::BoxFuture"),
    (
        "shell/ports/organization.rs",
        "stores::organization::OrgSaveError",
    ),
    (
        "shell/ports/organization.rs",
        "stores::organization::OrganizationPort",
    ),
    ("shell/ports/organization.rs", "stores::ports::BoxFuture"),
    ("shell/ports/parental.rs", "stores::parental::ParentalPort"),
    ("shell/ports/parental.rs", "stores::ports::BoxFuture"),
    (
        "shell/ports/playlists.rs",
        "stores::playlists::PlaylistSaveError",
    ),
    (
        "shell/ports/playlists.rs",
        "stores::playlists::PlaylistsPort",
    ),
    ("shell/ports/playlists.rs", "stores::ports::BoxFuture"),
    ("shell/ports/recordings.rs", "stores::ports::BoxFuture"),
    (
        "shell/ports/recordings.rs",
        "stores::recordings::RecordingsPort",
    ),
    (
        "shell/ports/remote_editor.rs",
        "stores::remote_editor::RemoteEditorPort",
    ),
    ("shell/ports/search.rs", "stores::ports::BoxFuture"),
    ("shell/ports/search.rs", "stores::search::SearchPort"),
    ("shell/ports/settings.rs", "stores::ports::BoxFuture"),
    (
        "shell/ports/settings.rs",
        "stores::settings_screen::SettingsPort",
    ),
    ("shell/ports/updates.rs", "stores::ports::BoxFuture"),
    ("shell/ports/updates.rs", "stores::updates::UpdatesPort"),
    ("shell/ports/vod.rs", "stores::ports::BoxFuture"),
    ("shell/ports/vod.rs", "stores::vod::CatalogResult"),
    ("shell/ports/vod.rs", "stores::vod::VodPort"),
    ("shell/ports/wizard.rs", "stores::ports::BoxFuture"),
    (
        "shell/ports/wizard.rs",
        "stores::wizard::PickedPlaylistFile",
    ),
    (
        "shell/ports/wizard.rs",
        "stores::wizard::WizardImportUpdate",
    ),
    ("shell/ports/wizard.rs", "stores::wizard::WizardPort"),
    (
        "shell/remote_editor.rs",
        "stores::remote_editor::RemoteEditorStore",
    ),
    (
        "shell/remote_editor.rs",
        "stores::remote_editor::RemoteSnapshot",
    ),
    (
        "shell/remote_editor.rs",
        "stores::remote_editor::RemoteStatus",
    ),
    ("shell/startup_view.rs", "root::backup::pickers"),
    ("shell/startup_view.rs", "root::chrome::ChromeCommand"),
    ("shell/startup_view.rs", "root::chrome::apply"),
    ("shell/startup_view.rs", "root::chrome::keys_shown"),
    ("shell/startup_view.rs", "root::chrome::kit"),
    (
        "shell/startup_view.rs",
        "root::chrome::store_failure_scroll",
    ),
    (
        "shell/startup_view.rs",
        "root::chrome::store_startup_failure",
    ),
    (
        "shell/startup_view.rs",
        "root::chrome::store_startup_failure_untracked",
    ),
    ("shell/startup_view.rs", "root::chrome::touch_hook"),
    ("shell/startup_view.rs", "root::shared::theme"),
    ("stores/backup.rs", "stores::ports::BoxFuture"),
    ("stores/backup.rs", "stores::ports::NoticePort"),
    ("stores/backup.rs", "stores::ports::StoreNotice"),
    ("stores/backup.rs", "stores::ports::TaskPort"),
    ("stores/cast.rs", "stores::ports::BoxFuture"),
    ("stores/cast.rs", "stores::ports::KeyboardPort"),
    ("stores/cast.rs", "stores::ports::NoticePort"),
    ("stores/cast.rs", "stores::ports::StoreNotice"),
    ("stores/cast.rs", "stores::ports::TaskPort"),
    ("stores/chooser.rs", "stores::ports::BoxFuture"),
    ("stores/chooser.rs", "stores::ports::TaskPort"),
    ("stores/custom_groups.rs", "stores::ports::BoxFuture"),
    ("stores/custom_groups.rs", "stores::ports::KeyboardPort"),
    ("stores/custom_groups.rs", "stores::ports::TaskPort"),
    ("stores/epg_sources.rs", "stores::ports::BoxFuture"),
    ("stores/epg_sources.rs", "stores::ports::KeyboardPort"),
    ("stores/epg_sources.rs", "stores::ports::NoticePort"),
    ("stores/epg_sources.rs", "stores::ports::StoreNotice"),
    ("stores/epg_sources.rs", "stores::ports::TaskPort"),
    ("stores/guide_assign.rs", "stores::ports::BoxFuture"),
    ("stores/guide_assign.rs", "stores::ports::KeyboardPort"),
    ("stores/guide_assign.rs", "stores::ports::NoticePort"),
    ("stores/guide_assign.rs", "stores::ports::StoreNotice"),
    ("stores/guide_assign.rs", "stores::ports::TaskPort"),
    ("stores/guide_inspect.rs", "stores::ports::BoxFuture"),
    ("stores/guide_inspect.rs", "stores::ports::KeyboardPort"),
    ("stores/guide_inspect.rs", "stores::ports::TaskPort"),
    ("stores/guide_repair.rs", "stores::ports::BoxFuture"),
    ("stores/guide_repair.rs", "stores::ports::NoticePort"),
    ("stores/guide_repair.rs", "stores::ports::StoreNotice"),
    ("stores/guide_repair.rs", "stores::ports::TaskPort"),
    ("stores/menu.rs", "stores::ports::BoxFuture"),
    ("stores/menu.rs", "stores::ports::NoticePort"),
    ("stores/menu.rs", "stores::ports::StoreNotice"),
    ("stores/menu.rs", "stores::ports::TaskPort"),
    ("stores/organization.rs", "stores::ports::BoxFuture"),
    ("stores/organization.rs", "stores::ports::KeyboardPort"),
    ("stores/organization.rs", "stores::ports::NoticePort"),
    ("stores/organization.rs", "stores::ports::StoreNotice"),
    ("stores/organization.rs", "stores::ports::TaskPort"),
    ("stores/parental.rs", "stores::ports::BoxFuture"),
    ("stores/parental.rs", "stores::ports::KeyboardPort"),
    ("stores/parental.rs", "stores::ports::NoticePort"),
    ("stores/parental.rs", "stores::ports::StoreNotice"),
    ("stores/parental.rs", "stores::ports::TaskPort"),
    ("stores/playlists.rs", "stores::ports::BoxFuture"),
    ("stores/playlists.rs", "stores::ports::KeyboardPort"),
    ("stores/playlists.rs", "stores::ports::TaskPort"),
    ("stores/recordings.rs", "stores::ports::BoxFuture"),
    ("stores/recordings.rs", "stores::ports::NoticePort"),
    ("stores/recordings.rs", "stores::ports::StoreNotice"),
    ("stores/recordings.rs", "stores::ports::TaskPort"),
    ("stores/search.rs", "stores::ports::BoxFuture"),
    ("stores/search.rs", "stores::ports::KeyboardPort"),
    ("stores/search.rs", "stores::ports::NoticePort"),
    ("stores/search.rs", "stores::ports::StoreNotice"),
    ("stores/search.rs", "stores::ports::TaskPort"),
    ("stores/settings_screen.rs", "stores::ports::BoxFuture"),
    ("stores/settings_screen.rs", "stores::ports::KeyboardPort"),
    ("stores/settings_screen.rs", "stores::ports::NoticePort"),
    ("stores/settings_screen.rs", "stores::ports::StoreNotice"),
    ("stores/settings_screen.rs", "stores::ports::TaskPort"),
    ("stores/updates.rs", "stores::ports::BoxFuture"),
    ("stores/updates.rs", "stores::ports::NoticePort"),
    ("stores/updates.rs", "stores::ports::StoreNotice"),
    ("stores/updates.rs", "stores::ports::TaskPort"),
    ("stores/vod.rs", "stores::ports::BoxFuture"),
    ("stores/vod.rs", "stores::ports::TaskPort"),
    ("stores/window.rs", "stores::backup::BackupStore"),
    ("stores/window.rs", "stores::cast::CastStore"),
    (
        "stores/window.rs",
        "stores::channels_list::ChannelsListStore",
    ),
    ("stores/window.rs", "stores::chooser::ChooserStore"),
    ("stores/window.rs", "stores::chrome::ChromeStore"),
    (
        "stores/window.rs",
        "stores::custom_groups::CustomGroupsStore",
    ),
    ("stores/window.rs", "stores::epg_sources::EpgSourcesStore"),
    (
        "stores/window.rs",
        "stores::external_player::ExternalPlayerStore",
    ),
    (
        "stores/window.rs",
        "stores::favorites_editor::FavoritesEditorStore",
    ),
    ("stores/window.rs", "stores::guide::GuideStore"),
    ("stores/window.rs", "stores::guide_assign::GuideAssignStore"),
    (
        "stores/window.rs",
        "stores::guide_inspect::GuideInspectStore",
    ),
    ("stores/window.rs", "stores::guide_repair::GuideRepairStore"),
    ("stores/window.rs", "stores::media::MediaStore"),
    ("stores/window.rs", "stores::menu::MenuStore"),
    ("stores/window.rs", "stores::multiview::MultiviewStore"),
    (
        "stores/window.rs",
        "stores::organization::OrganizationStore",
    ),
    ("stores/window.rs", "stores::panels::PanelsStore"),
    ("stores/window.rs", "stores::parental::ParentalStore"),
    ("stores/window.rs", "stores::pip::PipStore"),
    ("stores/window.rs", "stores::play_bar::PlayBarStore"),
    ("stores/window.rs", "stores::player::PlayerStore"),
    (
        "stores/window.rs",
        "stores::player_windows::PlayerWindowsStore",
    ),
    ("stores/window.rs", "stores::playlists::PlaylistsStore"),
    ("stores/window.rs", "stores::rate_match::RateMatchStore"),
    ("stores/window.rs", "stores::recordings::RecordingsStore"),
    (
        "stores/window.rs",
        "stores::remote_editor::RemoteEditorStore",
    ),
    ("stores/window.rs", "stores::search::SearchStore"),
    ("stores/window.rs", "stores::settings_screen::SettingsStore"),
    ("stores/window.rs", "stores::shared::SharedStore"),
    ("stores/window.rs", "stores::updates::UpdatesStore"),
    ("stores/window.rs", "stores::vod::VodStore"),
    ("stores/window.rs", "stores::wizard::WizardStore"),
    ("stores/wizard.rs", "stores::ports::BoxFuture"),
    ("stores/wizard.rs", "stores::ports::ClipboardPort"),
    ("stores/wizard.rs", "stores::ports::KeyboardPort"),
    ("stores/wizard.rs", "stores::ports::NoticePort"),
    ("stores/wizard.rs", "stores::ports::StoreNotice"),
    ("stores/wizard.rs", "stores::ports::TaskPort"),
    (
        "wiring/capabilities.rs",
        "root::recordings::library_offered",
    ),
    ("wiring/data/pages.rs", "root::guide::focus"),
    ("wiring/data/pages.rs", "root::player::playback"),
    ("wiring/data/pages.rs", "root::player::playing"),
    ("wiring/data/pages.rs", "root::player::surface"),
    ("wiring/data/pages.rs", "root::shared::data_version"),
    ("wiring/data/stored.rs", "root::shared::data_version"),
    ("wiring/data/stored.rs", "root::shared::library_version"),
    (
        "wiring/guide_window_walkthrough.rs",
        "root::chrome::ChromeCommand",
    ),
    ("wiring/guide_window_walkthrough.rs", "root::chrome::apply"),
    ("wiring/listen.rs", "root::chrome::touched"),
    ("wiring/listen.rs", "root::media::is_muted"),
    ("wiring/listen.rs", "root::media::unmute_if_muted"),
    ("wiring/listen.rs", "root::multiview::state"),
    ("wiring/listen.rs", "root::player::surface"),
    ("wiring/listen.rs", "root::player_windows::WindowCommand"),
    ("wiring/listen.rs", "root::player_windows::any_open"),
    ("wiring/listen.rs", "root::player_windows::command"),
    (
        "wiring/listen.rs",
        "root::player_windows::is_surface_sounding",
    ),
    (
        "wiring/listen.rs",
        "root::player_windows::on_surface_untracked",
    ),
    ("wiring/navigation.rs", "root::chooser::close"),
    ("wiring/navigation.rs", "root::chooser::open"),
    ("wiring/navigation.rs", "root::chooser::open_more"),
    ("wiring/navigation.rs", "root::chooser::open_remove_missing"),
    ("wiring/navigation.rs", "root::epg_sources::open"),
    ("wiring/navigation.rs", "root::menu::close"),
    (
        "wiring/navigation.rs",
        "root::menu::empty_group_settings_available",
    ),
    ("wiring/navigation.rs", "root::menu::has_group_options"),
    (
        "wiring/navigation.rs",
        "root::menu::offer_external_player_reset",
    ),
    ("wiring/navigation.rs", "root::menu::open"),
    ("wiring/navigation.rs", "root::menu::open_at"),
    ("wiring/navigation.rs", "root::menu::open_channel"),
    (
        "wiring/navigation.rs",
        "root::menu::open_empty_group_settings",
    ),
    ("wiring/navigation.rs", "root::menu::open_group_options"),
    ("wiring/navigation.rs", "root::menu::open_playlist_options"),
    ("wiring/navigation.rs", "root::menu::open_playlist_order"),
    ("wiring/navigation.rs", "root::menu::open_timeline_context"),
    ("wiring/navigation.rs", "root::menu::perform"),
    (
        "wiring/navigation.rs",
        "root::organization::open_playlist_reorder",
    ),
    ("wiring/navigation.rs", "root::player::player"),
    ("wiring/navigation.rs", "root::player::surface"),
    (
        "wiring/navigation.rs",
        "root::playlists::choose_for_management",
    ),
    ("wiring/navigation.rs", "root::playlists::open"),
    ("wiring/navigation.rs", "root::shared::picture_for_channel"),
    ("wiring/navigation.rs", "root::wizard::open_add"),
    ("wiring/navigation.rs", "stores::window::WindowStores"),
    (
        "wiring/navigation.rs",
        "stores::window::WindowStores.parental",
    ),
    ("wiring/performance_probe.rs", "root::chrome::ChromeCommand"),
    ("wiring/performance_probe.rs", "root::chrome::apply"),
    (
        "wiring/performance_probe.rs",
        "root::chrome::performance_untracked",
    ),
    (
        "wiring/performance_probe.rs",
        "root::chrome::record_performance_render",
    ),
    ("wiring/performance_probe.rs", "root::guide::GuideCommand"),
    ("wiring/performance_probe.rs", "root::guide::command"),
    (
        "wiring/performance_probe.rs",
        "root::guide::visible_rows_untracked",
    ),
    (
        "wiring/performance_probe.rs",
        "root::player::playing_untracked",
    ),
    ("wiring/performance_probe.rs", "root::player::try_player"),
    (
        "wiring/performance_probe.rs",
        "root::shared::library_shown_untracked",
    ),
    ("wiring/runtime_events.rs", "root::chrome::ChromeCommand"),
    ("wiring/runtime_events.rs", "root::chrome::apply"),
    ("wiring/runtime_events.rs", "root::favorites_editor::close"),
    ("wiring/runtime_events.rs", "root::guide::GuideCommand"),
    ("wiring/runtime_events.rs", "root::guide::command"),
    ("wiring/runtime_events.rs", "root::live_tune::admitted"),
    ("wiring/runtime_events.rs", "root::live_tune::enforce"),
    ("wiring/runtime_events.rs", "root::menu::catalog_changed"),
    (
        "wiring/runtime_events.rs",
        "root::menu::invalidate_shifted_context",
    ),
    ("wiring/runtime_events.rs", "root::panels::show_playing"),
    (
        "wiring/runtime_events.rs",
        "root::player::playing_untracked",
    ),
    ("wiring/runtime_events.rs", "root::playlists::close"),
    ("wiring/runtime_events.rs", "root::playlists::open"),
    (
        "wiring/runtime_events.rs",
        "root::recordings::invalidate_context",
    ),
    (
        "wiring/runtime_events.rs",
        "root::recordings::on_startup_recovered",
    ),
    (
        "wiring/runtime_events.rs",
        "root::search::refresh_saved_history",
    ),
    (
        "wiring/runtime_events.rs",
        "root::settings_screen::save_failed",
    ),
    ("wiring/runtime_events.rs", "root::shared::SharedCommand"),
    ("wiring/runtime_events.rs", "root::shared::apply"),
    (
        "wiring/runtime_events.rs",
        "root::shared::library_catalog_shown_untracked",
    ),
    ("wiring/runtime_events.rs", "root::wizard::open_first_run"),
    ("wiring/runtime_wiring.rs", "root::live_tune::bind"),
    (
        "wiring/runtime_wiring.rs",
        "root::player::playing_untracked",
    ),
    ("wiring/runtime_wiring.rs", "root::recordings::bind"),
    (
        "wiring/runtime_wiring.rs",
        "root::search::load_saved_history",
    ),
    ("wiring/settings_offer.rs", "root::backup::offered"),
    ("wiring/settings_offer.rs", "root::backup::pickers"),
    ("wiring/settings_wiring.rs", "root::guide::GuideCommand"),
    ("wiring/settings_wiring.rs", "root::guide::command"),
    ("wiring/settings_wiring.rs", "root::guide::focus_untracked"),
    ("wiring/settings_wiring.rs", "root::panels::PanelCommand"),
    ("wiring/settings_wiring.rs", "root::panels::command"),
    ("wiring/settings_wiring.rs", "root::shared::SharedCommand"),
    ("wiring/settings_wiring.rs", "root::shared::apply"),
    ("wiring/settings_wiring.rs", "root::shared::settings_facts"),
    (
        "wiring/settings_wiring.rs",
        "root::shared::settings_version",
    ),
];

/// Trend-only shrink-only per-tree counts: shipped `.set(` / `.update(` /
/// `.try_set(` writes through legacy `Ui` sub-handle paths outside the owning
/// module.
const EXTERNAL_SIGNAL_WRITE_LIMITS: &[(&str, usize)] = &[
    ("crate", 0),
    ("guide", 0),
    ("host", 0),
    ("kit", 0),
    ("library_ui", 0),
    ("playback", 0),
    ("root", 0),
    ("screens", 0),
    ("shell", 0),
    ("stores", 0),
    ("wiring", 0),
];

/// Trend-only shrink-only per-tree counts: shipped runtime and settings
/// references in drawing/view files.
const VIEW_RUNTIME_SETTINGS_REF_LIMITS: &[(&str, usize)] = &[
    ("guide", 62),
    ("library_ui", 0),
    ("playback", 46),
    ("screens", 0),
    ("shell", 38),
];

/// Resolve both `crate::...` and relative `super::...` paths to crate-rooted
/// module paths (including intra-tree `super::sibling` references).
fn resolved_paths(source: &str, file: &str) -> BTreeSet<Vec<String>> {
    let mut resolved = BTreeSet::new();
    for path in paths_from(source, "crate") {
        resolved.insert(path.into_iter().map(str::to_owned).collect());
    }
    let module_parts: Vec<&str> = file
        .strip_suffix("/mod.rs")
        .or_else(|| file.strip_suffix(".rs"))
        .unwrap_or(file)
        .split('/')
        .collect();
    for path in paths_from(source, "super") {
        let parents = path.iter().take_while(|part| **part == "super").count() + 1;
        let tail = &path[parents - 1..];
        if tail.is_empty() {
            continue;
        }
        let keep = module_parts.len().saturating_sub(parents);
        let mut full: Vec<String> = module_parts[..keep]
            .iter()
            .map(|part| (*part).to_owned())
            .collect();
        full.extend(tail.iter().map(|part| (*part).to_owned()));
        resolved.insert(full);
    }
    resolved
}

fn expand_owned_files(root: &Path, roots: &[&str]) -> BTreeSet<String> {
    let mut expanded = BTreeSet::new();
    for &entry in roots {
        expanded.insert(entry.to_owned());
        let stem = entry
            .strip_suffix("/mod.rs")
            .or_else(|| entry.strip_suffix(".rs"))
            .unwrap_or(entry);
        let child_dir = root.join(stem);
        if child_dir.is_dir() {
            let mut children = Vec::new();
            sources(&child_dir, &mut children);
            for child in children {
                let name = file_name(root, &child);
                if !name.ends_with("/tests.rs") {
                    expanded.insert(name);
                }
            }
        }
    }
    expanded
}

fn visible_signal_fields(source: &str) -> Vec<String> {
    const REACTIVE: &[&str] = &["Signal", "ReadSignal", "Memo", "Stored", "RequestUi"];
    let tokens = rust_tokens(source);
    let mut violations = Vec::new();
    let mut i = 0usize;
    while i < tokens.len() {
        if tokens[i] != "pub" {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        if tokens.get(j) == Some(&"(") {
            let mut vis = 1usize;
            j += 1;
            while j < tokens.len() && vis > 0 {
                match tokens[j] {
                    "(" => vis += 1,
                    ")" => vis -= 1,
                    _ => {}
                }
                j += 1;
            }
        }
        match tokens.get(j).copied() {
            // Public/crate-visible getter returning a writable reactive handle directly.
            Some("fn") => {
                let mut k = j + 1;
                while k < tokens.len() && !matches!(tokens[k], "{" | ";") {
                    if tokens[k] == "-" && tokens.get(k + 1) == Some(&">") {
                        k += 2;
                        while k < tokens.len() && !matches!(tokens[k], "{" | ";" | "where") {
                            if REACTIVE.contains(&tokens[k]) && tokens.get(k + 1) == Some(&"<") {
                                violations.push(format!("pub fn -> {}<...>", tokens[k]));
                                break;
                            }
                            k += 1;
                        }
                        break;
                    }
                    k += 1;
                }
            }
            Some("struct" | "enum" | "trait" | "type" | "const" | "static" | "mod" | "use") => {}
            // Tuple struct field: `pub(crate) Signal<...>`
            Some(kind) if REACTIVE.contains(&kind) && tokens.get(j + 1) == Some(&"<") => {
                violations.push(format!("pub {kind}<...>"));
            }
            // Named struct field (single-line or multi-line): `pub(crate) name: Signal<...>`
            Some(field) if tokens.get(j + 1) == Some(&":") => {
                let mut k = j + 2;
                let mut depth = 0usize;
                while k < tokens.len() {
                    if REACTIVE.contains(&tokens[k]) && tokens.get(k + 1) == Some(&"<") {
                        violations.push(format!("pub {field}: {}<...>", tokens[k]));
                        break;
                    }
                    match tokens[k] {
                        "<" | "(" | "{" | "[" => depth += 1,
                        ">" if tokens.get(k.saturating_sub(1)) != Some(&"-") => {
                            depth = depth.saturating_sub(1);
                        }
                        ")" | "}" | "]" => depth = depth.saturating_sub(1),
                        "," | ";" if depth == 0 => break,
                        _ => {}
                    }
                    k += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    violations
}

fn generic_mutators(source: &str, check_page_updates: bool) -> Vec<String> {
    let tokens = rust_tokens(source);
    let mut violations = Vec::new();
    let mut i = 0usize;
    while i < tokens.len() {
        // Check public / pub(...) function signatures for Fn/FnMut/FnOnce taking &mut.
        if tokens[i] == "pub" {
            let mut j = i + 1;
            if tokens.get(j) == Some(&"(") {
                let mut vis = 1usize;
                j += 1;
                while j < tokens.len() && vis > 0 {
                    match tokens[j] {
                        "(" => vis += 1,
                        ")" => vis -= 1,
                        _ => {}
                    }
                    j += 1;
                }
            }
            if tokens.get(j) == Some(&"fn") {
                let mut k = j + 1;
                while k < tokens.len() && !matches!(tokens[k], "{" | ";") {
                    if matches!(tokens[k], "Fn" | "FnMut" | "FnOnce")
                        && tokens.get(k + 1) == Some(&"(")
                    {
                        let mut p = k + 2;
                        let mut paren = 1usize;
                        while p < tokens.len() && paren > 0 {
                            match tokens[p] {
                                "(" => paren += 1,
                                ")" => paren -= 1,
                                "&" => {
                                    let next = tokens.get(p + 1).copied();
                                    let after_lt = if next == Some("'") {
                                        tokens.get(p + 3).copied()
                                    } else {
                                        next
                                    };
                                    if after_lt == Some("mut") {
                                        violations.push(format!("{}(&mut ...)", tokens[k]));
                                        break;
                                    }
                                }
                                _ => {}
                            }
                            p += 1;
                        }
                    }
                    k += 1;
                }
            }
        }
        if tokens[i] == "RequestUi"
            && tokens.get(i + 1) == Some(&"::")
            && tokens.get(i + 2) == Some(&"update")
        {
            violations.push("RequestUi::update".to_owned());
        }
        if check_page_updates
            && tokens[i] == "."
            && tokens.get(i + 1) == Some(&"update")
            && tokens.get(i + 2) == Some(&"(")
            && tokens.get(i + 3) == Some(&"|")
        {
            violations.push(".update(|...|)".to_owned());
        }
        i += 1;
    }
    violations
}

fn ambient_service_calls(source: &str, file: &str) -> Vec<String> {
    let mut violations = Vec::new();
    for path in resolved_paths(source, file) {
        let first = path.first().map(String::as_str);
        let second = path.get(1).map(String::as_str);
        if first == Some("wiring")
            && matches!(
                second,
                Some("runtime_owner" | "settings" | "settings_wiring" | "data" | "*") | None
            )
        {
            violations.push(format!("crate::{}", path.join("::")));
        } else if first == Some("schedule") {
            violations.push("crate::schedule".to_owned());
        }
    }
    let tokens = rust_tokens(source);
    for (i, &tok) in tokens.iter().enumerate() {
        if matches!(tok, "runtime" | "schedule")
            && tokens.get(i + 1) == Some(&"(")
            && tokens.get(i + 2) == Some(&")")
            && tokens.get(i.saturating_sub(1)) != Some(&".")
            && tokens.get(i.saturating_sub(1)) != Some(&"fn")
        {
            violations.push(format!("{tok}()"));
        }
        if matches!(tok, "settings" | "settings_wiring")
            && tokens.get(i + 1) == Some(&"::")
            && let Some(&member) = tokens.get(i + 2)
        {
            violations.push(format!("{tok}::{member}"));
        }
    }
    violations
}

fn page_runtime_or_settings_refs(source: &str, file: &str) -> Vec<String> {
    let mut violations = ambient_service_calls(source, file);
    let tokens = rust_tokens(source);
    for (i, &tok) in tokens.iter().enumerate() {
        if matches!(tok, "iptv_runtime" | "iptv_settings")
            || (matches!(tok, "Runtime" | "Settings")
                && tokens.get(i.saturating_sub(1)) != Some(&"fn"))
        {
            violations.push(tok.to_owned());
        }
    }
    violations
}

fn sibling_feature_imports(
    root: &Path,
    store_name: &str,
    own_files: &BTreeSet<String>,
    file: &str,
    source: &str,
) -> Vec<String> {
    let mut violations = Vec::new();
    for path in resolved_paths(source, file) {
        let Some(first) = path.first().map(String::as_str) else {
            continue;
        };
        let (tree, target_module) = if FEATURE_TREES.contains(&first) || first == "stores" {
            let Some(second) = path.get(1).map(String::as_str) else {
                violations.push(path.join("::"));
                continue;
            };
            (first, second)
        } else if let Some(tree) = FEATURE_TREES
            .into_iter()
            .find(|tree| is_module_in(root, tree, first))
        {
            (tree, first)
        } else {
            continue;
        };
        if matches!(target_module, "*" | "self") {
            violations.push(path.join("::"));
            continue;
        }
        let exact_file = format!("{tree}/{target_module}.rs");
        let dir_prefix = format!("{tree}/{target_module}/");
        let is_self = (tree == "stores"
            && (target_module == store_name || target_module == "ports"))
            || own_files
                .iter()
                .any(|own| own == &exact_file || own.starts_with(&dir_prefix));
        if !is_self {
            violations.push(path.join("::"));
        }
    }
    violations
}

fn skip_balanced(tokens: &[&str], mut i: usize, open: &str, close: &str) -> usize {
    if tokens.get(i) != Some(&open) {
        return i;
    }
    let mut depth = 1usize;
    i += 1;
    while i < tokens.len() && depth > 0 {
        if tokens[i] == open {
            depth += 1;
        } else if tokens[i] == close
            && !(close == ">" && tokens.get(i.saturating_sub(1)) == Some(&"-"))
        {
            depth -= 1;
        }
        i += 1;
    }
    i
}

fn store_needs(source: &str, raw_source: &str, file: &str) -> BTreeSet<String> {
    let mut needs = BTreeSet::new();
    let tokens = rust_tokens(raw_source);

    // Collect local type aliases (`type Foo = ...;`) and local enums (`enum Cmd { A, B }`)
    // so command-enum hook parameters expand to one counted need per variant.
    let mut fn_aliases = BTreeSet::new();
    let mut alias_rhs: BTreeMap<&str, &[&str]> = BTreeMap::new();
    let mut local_enums: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut idx = 0usize;
    while idx + 2 < tokens.len() {
        if tokens[idx] == "type" && tokens[idx + 1].chars().next().is_some_and(is_word) {
            let alias = tokens[idx + 1];
            let mut j = skip_balanced(&tokens, idx + 2, "<", ">");
            if tokens.get(j) == Some(&"=") {
                j += 1;
                let rhs_start = j;
                while j < tokens.len() && tokens[j] != ";" {
                    j += 1;
                }
                let rhs = &tokens[rhs_start..j];
                alias_rhs.insert(alias, rhs);
                if rhs.iter().any(|t| matches!(*t, "Fn" | "FnMut" | "FnOnce")) {
                    fn_aliases.insert(alias);
                }
                idx = j + 1;
                continue;
            }
        }
        if tokens[idx] == "enum" && tokens[idx + 1].chars().next().is_some_and(is_word) {
            let enum_name = tokens[idx + 1];
            let mut j = skip_balanced(&tokens, idx + 2, "<", ">");
            while j < tokens.len() && !matches!(tokens[j], "{" | ";") {
                j += 1;
            }
            if tokens.get(j) == Some(&"{") {
                let end = skip_balanced(&tokens, j, "{", "}");
                let mut variants = Vec::new();
                let mut k = j + 1;
                while k < end.saturating_sub(1) {
                    if tokens[k] == "#" && tokens.get(k + 1) == Some(&"[") {
                        k = skip_balanced(&tokens, k + 1, "[", "]");
                        continue;
                    }
                    if tokens[k].chars().next().is_some_and(is_word) {
                        variants.push(tokens[k]);
                        k += 1;
                        let mut d = 0usize;
                        while k < end.saturating_sub(1) {
                            match tokens[k] {
                                "(" | "{" | "[" => d += 1,
                                ")" | "}" | "]" => d = d.saturating_sub(1),
                                "," if d == 0 => {
                                    k += 1;
                                    break;
                                }
                                _ => {}
                            }
                            k += 1;
                        }
                        continue;
                    }
                    k += 1;
                }
                if !variants.is_empty() {
                    local_enums.insert(enum_name, variants);
                }
                idx = end;
                continue;
            }
        }
        idx += 1;
    }

    fn hook_param_enums<'a>(
        ty: &[&'a str],
        alias_rhs: &BTreeMap<&'a str, &[&'a str]>,
        local_enums: &BTreeMap<&'a str, Vec<&'a str>>,
        out: &mut Vec<&'a str>,
    ) {
        let mut p = 0usize;
        while p < ty.len() {
            if matches!(ty[p], "Fn" | "FnMut" | "FnOnce") && ty.get(p + 1) == Some(&"(") {
                let end = skip_balanced(ty, p + 1, "(", ")");
                for &tok in &ty[p + 2..end.saturating_sub(1)] {
                    if local_enums.contains_key(tok) && !out.contains(&tok) {
                        out.push(tok);
                    }
                }
                p = end;
                continue;
            }
            if let Some(&rhs) = alias_rhs.get(ty[p]) {
                hook_param_enums(rhs, alias_rhs, local_enums, out);
            }
            p += 1;
        }
    }

    let mut i = 0usize;
    while i < tokens.len() {
        // Every `*Hooks` struct field in a store file is a cross-owner callback need
        // (supports generic `<...>`, `where ...`, and tuple structs).
        if tokens[i] == "struct"
            && let Some(&name) = tokens.get(i + 1)
            && name.ends_with("Hooks")
        {
            let mut j = skip_balanced(&tokens, i + 2, "<", ">");
            if tokens.get(j) == Some(&"(") {
                let end = skip_balanced(&tokens, j, "(", ")");
                let mut field_idx = 0usize;
                let mut k = j + 1;
                let mut depth = 0usize;
                while k < end.saturating_sub(1) {
                    if depth == 0 && !matches!(tokens[k], "," | "pub") {
                        needs.insert(format!("{name}::{field_idx}"));
                        field_idx += 1;
                        while k < end.saturating_sub(1) {
                            match tokens[k] {
                                "<" | "(" | "{" | "[" => depth += 1,
                                ">" if tokens.get(k.saturating_sub(1)) != Some(&"-") => {
                                    depth = depth.saturating_sub(1);
                                }
                                ")" | "}" | "]" => depth = depth.saturating_sub(1),
                                "," if depth == 0 => {
                                    k += 1;
                                    break;
                                }
                                _ => {}
                            }
                            k += 1;
                        }
                        continue;
                    }
                    k += 1;
                }
                i = end;
                continue;
            }
            while j < tokens.len() && !matches!(tokens[j], "{" | ";") {
                j += 1;
            }
            if tokens.get(j) == Some(&"{") {
                j += 1;
                let mut depth = 0usize;
                while j < tokens.len() {
                    if depth == 0 && tokens[j] == "}" {
                        break;
                    }
                    if depth == 0 && tokens[j] == "#" && tokens.get(j + 1) == Some(&"[") {
                        j = skip_balanced(&tokens, j + 1, "[", "]");
                        continue;
                    }
                    if depth == 0 && tokens[j] == "pub" {
                        j += 1;
                        j = skip_balanced(&tokens, j, "(", ")");
                        continue;
                    }
                    if depth == 0
                        && tokens[j].chars().next().is_some_and(is_word)
                        && tokens.get(j + 1) == Some(&":")
                    {
                        let field_name = tokens[j];
                        j += 2;
                        let ty_start = j;
                        let mut ty_end = j;
                        while j < tokens.len() {
                            match tokens[j] {
                                "<" | "(" | "{" | "[" => depth += 1,
                                ">" if tokens.get(j.saturating_sub(1)) != Some(&"-") => {
                                    depth = depth.saturating_sub(1);
                                }
                                ")" | "]" => depth = depth.saturating_sub(1),
                                "}" if depth > 0 => depth -= 1,
                                "}" | "," if depth == 0 => {
                                    ty_end = j;
                                    if tokens[j] == "," {
                                        j += 1;
                                    }
                                    break;
                                }
                                _ => {}
                            }
                            j += 1;
                        }
                        let mut param_enums = Vec::new();
                        hook_param_enums(
                            &tokens[ty_start..ty_end],
                            &alias_rhs,
                            &local_enums,
                            &mut param_enums,
                        );
                        if param_enums.is_empty() {
                            needs.insert(format!("{name}::{field_name}"));
                        } else {
                            for enum_name in param_enums {
                                for variant in &local_enums[enum_name] {
                                    needs.insert(format!("{name}::{field_name}::{variant}"));
                                }
                            }
                        }
                        continue;
                    }
                    j += 1;
                }
                i = j + 1;
                continue;
            }
        }
        // Catch closure arguments passed directly into store constructors (`new` / `with_*`),
        // including generic `<F: Fn()>`, `where F: Fn()`, `mut cb`, and local closure type aliases.
        if tokens[i] == "fn"
            && let Some(&fn_name) = tokens.get(i + 1)
            && (fn_name == "new" || fn_name.starts_with("with_"))
        {
            let mut fn_type_params = BTreeSet::new();
            let mut j = i + 2;
            if tokens.get(j) == Some(&"<") {
                let gen_end = skip_balanced(&tokens, j, "<", ">");
                let mut g = j + 1;
                while g < gen_end.saturating_sub(1) {
                    if tokens[g].chars().next().is_some_and(is_word)
                        && tokens.get(g + 1) == Some(&":")
                    {
                        let tp = tokens[g];
                        let mut b = g + 2;
                        let mut d = 0usize;
                        while b < gen_end.saturating_sub(1) {
                            match tokens[b] {
                                "<" | "(" | "[" => d += 1,
                                ">" if tokens.get(b.saturating_sub(1)) != Some(&"-") => {
                                    d = d.saturating_sub(1);
                                }
                                ")" | "]" => d = d.saturating_sub(1),
                                "," if d == 0 => break,
                                "Fn" | "FnMut" | "FnOnce" => {
                                    fn_type_params.insert(tp);
                                }
                                _ => {}
                            }
                            b += 1;
                        }
                        g = b + 1;
                        continue;
                    }
                    g += 1;
                }
                j = gen_end;
            }
            if tokens.get(j) == Some(&"(") {
                let params_start = j + 1;
                let params_end = skip_balanced(&tokens, j, "(", ")").saturating_sub(1);
                // Scan optional `where ... {` clause for closure bounds on generic params.
                let mut w = params_end + 1;
                while w < tokens.len() && !matches!(tokens[w], "{" | ";") {
                    if tokens[w] == "where" {
                        w += 1;
                        while w < tokens.len() && !matches!(tokens[w], "{" | ";") {
                            if tokens[w].chars().next().is_some_and(is_word)
                                && tokens.get(w + 1) == Some(&":")
                            {
                                let tp = tokens[w];
                                let mut b = w + 2;
                                let mut d = 0usize;
                                while b < tokens.len() && !matches!(tokens[b], "{" | ";") {
                                    match tokens[b] {
                                        "<" | "(" | "[" => d += 1,
                                        ">" if tokens.get(b.saturating_sub(1)) != Some(&"-") => {
                                            d = d.saturating_sub(1);
                                        }
                                        ")" | "]" => d = d.saturating_sub(1),
                                        "," if d == 0 => break,
                                        "Fn" | "FnMut" | "FnOnce" => {
                                            fn_type_params.insert(tp);
                                        }
                                        _ => {}
                                    }
                                    b += 1;
                                }
                                w = b + 1;
                                continue;
                            }
                            w += 1;
                        }
                        break;
                    }
                    w += 1;
                }
                // Split parameter list at top-level commas and check each parameter's type.
                let mut p = params_start;
                let mut arg_start = params_start;
                let mut depth = 0usize;
                while p <= params_end {
                    let at_end = p == params_end;
                    let is_comma = !at_end && depth == 0 && tokens[p] == ",";
                    if at_end || is_comma {
                        let slice = &tokens[arg_start..p];
                        if let Some(colon) = slice.iter().position(|t| *t == ":") {
                            let param = slice[..colon]
                                .iter()
                                .rev()
                                .copied()
                                .find(|t| t.chars().next().is_some_and(is_word) && *t != "mut");
                            let ty = &slice[colon + 1..];
                            let is_cb = ty.iter().any(|t| {
                                matches!(*t, "Fn" | "FnMut" | "FnOnce")
                                    || fn_type_params.contains(t)
                                    || fn_aliases.contains(t)
                            });
                            if is_cb && let Some(param) = param {
                                needs.insert(format!("{fn_name}::{param}"));
                            }
                        }
                        arg_start = p + 1;
                    } else if !at_end {
                        match tokens[p] {
                            "(" | "<" | "[" | "{" => depth += 1,
                            ">" if tokens.get(p.saturating_sub(1)) != Some(&"-") => {
                                depth = depth.saturating_sub(1);
                            }
                            ")" | "]" | "}" => depth = depth.saturating_sub(1),
                            _ => {}
                        }
                    }
                    p += 1;
                }
                i = params_end + 1;
                continue;
            }
        }
        i += 1;
    }
    // Every `root::*` operation called from a store file is also a cross-owner need.
    for path in resolved_paths(source, file) {
        if path.first().map(String::as_str) == Some("root") && path.len() >= 3 {
            needs.insert(format!("root::{}::{}", path[1], path[2]));
        }
    }
    needs
}

fn names_window_stores(source: &str) -> bool {
    rust_tokens(source).contains(&"WindowStores")
}

fn local_enum_variants<'a>(tokens: &[&'a str]) -> BTreeMap<&'a str, Vec<&'a str>> {
    let mut local_enums: BTreeMap<&'a str, Vec<&'a str>> = BTreeMap::new();
    let mut idx = 0usize;
    while idx + 2 < tokens.len() {
        if tokens[idx] == "enum" && tokens[idx + 1].chars().next().is_some_and(is_word) {
            let enum_name = tokens[idx + 1];
            let mut j = skip_balanced(tokens, idx + 2, "<", ">");
            while j < tokens.len() && !matches!(tokens[j], "{" | ";") {
                j += 1;
            }
            if tokens.get(j) == Some(&"{") {
                let end = skip_balanced(tokens, j, "{", "}");
                let mut variants = Vec::new();
                let mut k = j + 1;
                while k < end.saturating_sub(1) {
                    if tokens[k] == "#" && tokens.get(k + 1) == Some(&"[") {
                        k = skip_balanced(tokens, k + 1, "[", "]");
                        continue;
                    }
                    if tokens[k].chars().next().is_some_and(is_word) {
                        variants.push(tokens[k]);
                        k += 1;
                        let mut d = 0usize;
                        while k < end.saturating_sub(1) {
                            match tokens[k] {
                                "(" | "{" | "[" => d += 1,
                                ")" | "}" | "]" => d = d.saturating_sub(1),
                                "," if d == 0 => {
                                    k += 1;
                                    break;
                                }
                                _ => {}
                            }
                            k += 1;
                        }
                        continue;
                    }
                    k += 1;
                }
                if !variants.is_empty() {
                    local_enums.insert(enum_name, variants);
                }
                idx = end;
                continue;
            }
        }
        idx += 1;
    }
    local_enums
}

fn store_public_functions(source: &str) -> usize {
    let tokens = rust_tokens(source);
    let local_enums = local_enum_variants(&tokens);
    let mut count = 0usize;
    let mut i = 0usize;
    while i < tokens.len() {
        if tokens[i] != "pub" {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        if tokens.get(j) == Some(&"(") {
            let mut depth = 1usize;
            j += 1;
            while j < tokens.len() && depth > 0 {
                match tokens[j] {
                    "(" => depth += 1,
                    ")" => depth -= 1,
                    _ => {}
                }
                j += 1;
            }
        }
        while let Some(&qual) = tokens.get(j) {
            if matches!(qual, "const" | "async" | "unsafe") {
                j += 1;
            } else if qual == "extern" {
                j += 1;
                if tokens.get(j) == Some(&"\"\"") {
                    j += 1;
                }
            } else {
                break;
            }
        }
        if tokens.get(j) == Some(&"fn")
            && tokens
                .get(j + 1)
                .is_some_and(|name| name.chars().next().is_some_and(is_word))
        {
            let mut k = skip_balanced(&tokens, j + 2, "<", ">");
            let mut enum_variant_sum = 0usize;
            if tokens.get(k) == Some(&"(") {
                let end = skip_balanced(&tokens, k, "(", ")");
                let mut p = k + 1;
                let mut depth = 0usize;
                let mut seen_enums = BTreeSet::new();
                while p < end.saturating_sub(1) {
                    match tokens[p] {
                        "(" | "<" | "[" | "{" => depth += 1,
                        ")" | "]" | "}" => depth = depth.saturating_sub(1),
                        ">" if tokens.get(p.saturating_sub(1)) != Some(&"-") => {
                            depth = depth.saturating_sub(1);
                        }
                        ":" if depth == 0 => {
                            let mut t = p + 1;
                            if tokens.get(t) == Some(&"&") {
                                t += 1;
                                if tokens.get(t) == Some(&"'") {
                                    t += 2;
                                }
                                if tokens.get(t) == Some(&"mut") {
                                    t += 1;
                                }
                            }
                            while tokens
                                .get(t)
                                .is_some_and(|w| w.chars().next().is_some_and(is_word))
                                && tokens.get(t + 1) == Some(&"::")
                            {
                                t += 2;
                            }
                            if let Some(&ty_name) = tokens.get(t)
                                && matches!(tokens.get(t + 1), Some(&"," | &")"))
                                && let Some(variants) = local_enums.get(ty_name)
                                && seen_enums.insert(ty_name)
                            {
                                enum_variant_sum += variants.len();
                            }
                        }
                        _ => {}
                    }
                    p += 1;
                }
                k = end;
            }
            count += enum_variant_sum.max(1);
            i = k;
            continue;
        }
        i += 1;
    }
    count
}

fn store_and_root_edges(source: &str, raw_source: &str, file: &str) -> BTreeSet<(String, String)> {
    let caller_stem = file
        .strip_suffix("/mod.rs")
        .or_else(|| file.strip_suffix(".rs"))
        .unwrap_or(file);
    let mut edges = BTreeSet::new();
    for path in resolved_paths(source, file) {
        let Some(area) = path.first().map(String::as_str) else {
            continue;
        };
        if !matches!(area, "stores" | "root") {
            continue;
        }
        let module = path.get(1).map(String::as_str).unwrap_or("");
        let op = path.get(2).map(String::as_str).unwrap_or("");
        // Exclude intra-module self-references inside the same store/root module.
        let own_prefix = format!("{area}/{module}");
        if !module.is_empty()
            && (caller_stem == own_prefix || caller_stem.starts_with(&format!("{own_prefix}/")))
        {
            continue;
        }
        assert!(
            path.len() >= 3 && !matches!(module, "*" | "self") && !matches!(op, "*" | "self"),
            "{file} imports `{}` at module/glob granularity; import individual operations so STORE_ROOT_OPERATION_EDGES tracks every edge",
            path.join("::")
        );
        edges.insert((file.to_owned(), format!("{area}::{module}::{op}")));
    }
    // Also record which specific store fields a caller reaches through
    // `WindowStores::of(...).<store>` so `WindowStores` never hides per-store coupling.
    let tokens = rust_tokens(raw_source);
    let mut i = 0usize;
    while i + 3 < tokens.len() {
        if tokens[i] == "WindowStores"
            && tokens[i + 1] == "::"
            && tokens[i + 2] == "of"
            && tokens[i + 3] == "("
        {
            let mut j = i + 4;
            let mut depth = 1usize;
            while j < tokens.len() && depth > 0 {
                match tokens[j] {
                    "(" => depth += 1,
                    ")" => depth -= 1,
                    _ => {}
                }
                j += 1;
            }
            if tokens.get(j) == Some(&".")
                && let Some(&field) = tokens.get(j + 1)
                && field.chars().next().is_some_and(is_word)
            {
                edges.insert((
                    file.to_owned(),
                    format!("stores::window::WindowStores.{field}"),
                ));
            }
            i = j;
            continue;
        }
        i += 1;
    }
    edges
}

fn external_signal_writes(source: &str) -> usize {
    const HANDLES: &[&str] = &[
        "app", "guide", "playback", "screens", "chrome", "cast", "player", "media", "library",
    ];
    let tokens = rust_tokens(source);
    let mut count = 0usize;
    for (i, &tok) in tokens.iter().enumerate() {
        if !matches!(tok, "set" | "update" | "try_set")
            || tokens.get(i + 1) != Some(&"(")
            || tokens.get(i.saturating_sub(1)) != Some(&".")
        {
            continue;
        }
        let mut cursor = i.saturating_sub(2);
        let mut segments = Vec::new();
        while let Some(&seg) = tokens.get(cursor) {
            if seg.chars().next().is_some_and(is_word) {
                segments.push(seg);
                if cursor >= 2 && tokens[cursor - 1] == "." {
                    cursor -= 2;
                    continue;
                }
            }
            break;
        }
        if segments.len() >= 2
            && segments.last() != Some(&"self")
            && segments[1..].iter().any(|seg| HANDLES.contains(seg))
        {
            count += 1;
        }
    }
    count
}

fn is_drawing_file(source: &str) -> bool {
    let tokens = rust_tokens(source);
    for (i, &tok) in tokens.iter().enumerate() {
        if matches!(tok, "IntoElement" | "AnyElement") {
            return true;
        }
        if tok == "View"
            && tokens.get(i.saturating_sub(1)) == Some(&">")
            && tokens.get(i.saturating_sub(2)) == Some(&"-")
        {
            return true;
        }
        if matches!(tok, "view" | "text" | "when")
            && tokens.get(i + 1) == Some(&"(")
            && !matches!(tokens.get(i.saturating_sub(1)), Some(&"::" | &"."))
        {
            return true;
        }
    }
    false
}

#[test]
fn converted_stores_stay_at_zero() {
    let (root, _) = app_sources();
    for store in CONVERTED_STORES {
        let store_files = expand_owned_files(&root, store.store_files);
        let page_files = expand_owned_files(&root, store.page_files);
        let port_files = expand_owned_files(&root, store.port_files);
        let own_files: BTreeSet<String> = store_files.union(&page_files).cloned().collect();
        let mut public_fns = 0usize;
        for file in &store_files {
            let raw = shipped(&std::fs::read_to_string(root.join(file)).unwrap());
            let source = shipped(&code(&root.join(file)));
            assert!(
                !names_window_stores(&raw),
                "converted store `{}` ({file}) names `WindowStores`",
                store.name
            );
            public_fns += store_public_functions(&raw);
            assert_eq!(
                ui_parameter_functions(&source),
                0,
                "converted store `{}` ({file}) still takes whole `Ui`",
                store.name
            );
            assert!(
                !resolved_paths(&source, file)
                    .iter()
                    .any(|p| p == &["Ui"] || p == &["ui", "Ui"]),
                "converted store `{}` ({file}) names whole `Ui`",
                store.name
            );
            assert!(
                visible_signal_fields(&source).is_empty(),
                "converted store `{}` ({file}) exposes signal fields: {:?}",
                store.name,
                visible_signal_fields(&source)
            );
            assert!(
                generic_mutators(&source, false).is_empty(),
                "converted store `{}` ({file}) exposes generic mutators: {:?}",
                store.name,
                generic_mutators(&source, false)
            );
            assert!(
                ambient_service_calls(&source, file).is_empty()
                    && !resolved_paths(&source, file)
                        .iter()
                        .any(|p| p.first().map(String::as_str) == Some("wiring")
                            && p.get(1).map(String::as_str) == Some("tasks")),
                "converted store `{}` ({file}) calls ambient services: {:?}",
                store.name,
                ambient_service_calls(&source, file)
            );
        }
        if let Some(&(_, limit)) = CONVERTED_STORE_PUBLIC_FN_EXCEPTIONS
            .iter()
            .find(|(name, _)| *name == store.name)
        {
            assert!(
                limit > STORE_PUBLIC_FN_BUDGET,
                "converted store `{}` exception ({limit}) is at or below budget ({STORE_PUBLIC_FN_BUDGET}); remove it from CONVERTED_STORE_PUBLIC_FN_EXCEPTIONS",
                store.name
            );
            assert_eq!(
                public_fns, limit,
                "converted store `{}` public function count changed (actual={public_fns}, limit={limit}); lower CONVERTED_STORE_PUBLIC_FN_EXCEPTIONS or remove it once <= {STORE_PUBLIC_FN_BUDGET}",
                store.name
            );
        } else {
            assert!(
                public_fns <= STORE_PUBLIC_FN_BUDGET,
                "converted store `{}` has {public_fns} public functions (budget={STORE_PUBLIC_FN_BUDGET}); replace single-value getters with view structs",
                store.name
            );
        }
        for file in &page_files {
            let raw = shipped(&std::fs::read_to_string(root.join(file)).unwrap());
            let source = shipped(&code(&root.join(file)));
            assert!(
                !names_window_stores(&raw),
                "converted store `{}` page ({file}) names `WindowStores`",
                store.name
            );
            assert_eq!(
                ui_parameter_functions(&source),
                0,
                "converted store `{}` page ({file}) still takes whole `Ui`",
                store.name
            );
            assert!(
                !resolved_paths(&source, file)
                    .iter()
                    .any(|p| p == &["Ui"] || p == &["ui", "Ui"]),
                "converted store `{}` page ({file}) names whole `Ui`",
                store.name
            );
            assert!(
                generic_mutators(&source, true).is_empty(),
                "converted store `{}` page ({file}) uses generic mutators: {:?}",
                store.name,
                generic_mutators(&source, true)
            );
            assert!(
                page_runtime_or_settings_refs(&source, file).is_empty(),
                "converted store `{}` page ({file}) references runtime or settings: {:?}",
                store.name,
                page_runtime_or_settings_refs(&source, file)
            );
        }
        for file in &port_files {
            let source = shipped(&code(&root.join(file)));
            assert_eq!(
                ui_parameter_functions(&source),
                0,
                "converted store `{}` port ({file}) still takes whole `Ui`",
                store.name
            );
            assert!(
                !resolved_paths(&source, file).iter().any(|p| p == &["Ui"]
                    || p == &["ui", "Ui"]
                    || p == &["ui", "*"]
                    || p == &["*"]),
                "converted store `{}` port ({file}) names whole `Ui`",
                store.name
            );
            assert!(
                visible_signal_fields(&source).is_empty(),
                "converted store `{}` port ({file}) exposes signal fields: {:?}",
                store.name,
                visible_signal_fields(&source)
            );
            assert!(
                generic_mutators(&source, false).is_empty(),
                "converted store `{}` port ({file}) exposes generic mutators: {:?}",
                store.name,
                generic_mutators(&source, false)
            );
            assert!(
                ambient_service_calls(&source, file).is_empty()
                    && !resolved_paths(&source, file)
                        .iter()
                        .any(|p| p.first().map(String::as_str) == Some("wiring")
                            && p.get(1).map(String::as_str) == Some("tasks")),
                "converted store `{}` port ({file}) calls ambient services: {:?}",
                store.name,
                ambient_service_calls(&source, file)
            );
            assert!(
                sibling_feature_imports(&root, store.name, &store_files, file, &source).is_empty(),
                "converted store `{}` port ({file}) imports feature pages or sibling stores: {:?}",
                store.name,
                sibling_feature_imports(&root, store.name, &store_files, file, &source)
            );
        }
        for file in &own_files {
            let source = shipped(&code(&root.join(file)));
            let siblings = sibling_feature_imports(&root, store.name, &own_files, file, &source);
            assert!(
                siblings.is_empty(),
                "converted store `{}` ({file}) imports sibling features: {siblings:?}",
                store.name,
            );
        }
    }
    for &(name, _) in CONVERTED_STORE_PUBLIC_FN_EXCEPTIONS {
        assert!(
            CONVERTED_STORES.iter().any(|store| store.name == name),
            "unknown store `{name}` in CONVERTED_STORE_PUBLIC_FN_EXCEPTIONS"
        );
    }
}

#[test]
fn converted_store_needs_match_checked_in_list() {
    assert!(
        CONVERTED_STORE_NEEDS
            .windows(2)
            .all(|pair| (pair[0].0, pair[0].1) < (pair[1].0, pair[1].1)),
        "CONVERTED_STORE_NEEDS must be strictly sorted by (store_name, need)"
    );
    for &(store, _, owner) in CONVERTED_STORE_NEEDS {
        assert!(
            CONVERTED_STORES.iter().any(|entry| entry.name == store),
            "unknown store `{store}` in CONVERTED_STORE_NEEDS"
        );
        assert!(
            KNOWN_NEED_OWNERS.contains(&owner),
            "unknown owner `{owner}` in CONVERTED_STORE_NEEDS for `{store}`; register valid owners in KNOWN_NEED_OWNERS"
        );
    }
    let (root, _) = app_sources();
    let mut found = BTreeSet::new();
    for store in CONVERTED_STORES {
        for file in expand_owned_files(&root, store.store_files) {
            let raw = shipped(&std::fs::read_to_string(root.join(&file)).unwrap());
            let source = shipped(&code(&root.join(&file)));
            for need in store_needs(&source, &raw, &file) {
                found.insert((store.name.to_owned(), need));
            }
        }
    }
    let expected: BTreeSet<(String, String)> = CONVERTED_STORE_NEEDS
        .iter()
        .map(|&(store, need, _)| (store.to_owned(), need.to_owned()))
        .collect();
    assert_eq!(
        found, expected,
        "converted store needs changed; list every cross-owner callback or root call with its owner in CONVERTED_STORE_NEEDS"
    );
}

/// Counts shipped `pub` / `pub(crate)` functions in a `src/root/*.rs` file
/// that only look up the window's store and forward to it (no cross-store
/// coordination, no `crate::` calls, no `effect`, no `match`/`for`).
fn root_forwarder_functions(raw_source: &str) -> usize {
    let tokens = rust_tokens(raw_source);
    let mut count = 0usize;
    let mut i = 0usize;
    let mut brace_depth = 0usize;
    while i < tokens.len() {
        match tokens[i] {
            "{" => {
                brace_depth += 1;
                i += 1;
                continue;
            }
            "}" => {
                brace_depth = brace_depth.saturating_sub(1);
                i += 1;
                continue;
            }
            _ => {}
        }
        if brace_depth == 0 && tokens[i] == "pub" {
            let mut j = i + 1;
            if tokens.get(j) == Some(&"(") {
                j = skip_balanced(&tokens, j, "(", ")");
            }
            while matches!(tokens.get(j).copied(), Some("async" | "const" | "unsafe")) {
                j += 1;
            }
            if tokens.get(j) == Some(&"fn") {
                while j < tokens.len() && !matches!(tokens[j], "{" | ";") {
                    j += 1;
                }
                if tokens.get(j) == Some(&"{") {
                    let end = skip_balanced(&tokens, j, "{", "}");
                    let body = &tokens[j + 1..end.saturating_sub(1)];
                    let looks_up_store = body.windows(2).any(|w| {
                        (w[0] == "store" && w[1] == "(") || (w[0] == "WindowStores" && w[1] == "::")
                    });
                    let has_coordination = body.iter().any(|&t| {
                        matches!(t, "crate" | "effect" | "match" | "for" | "while" | "loop")
                            || t.ends_with("Hooks")
                            || t.starts_with("Live")
                    });
                    if looks_up_store && !has_coordination {
                        count += 1;
                    }
                    i = end;
                    continue;
                }
            }
        }
        i += 1;
    }
    count
}

#[test]
fn root_file_budgets_match_checked_in_list() {
    assert!(
        ROOT_FILE_LIMITS
            .windows(2)
            .all(|pair| pair[0].0 < pair[1].0),
        "ROOT_FILE_LIMITS must be strictly sorted by file path"
    );
    let (root, files) = app_sources();
    let mut found = BTreeMap::new();
    for file in files {
        let name = file_name(&root, &file);
        if name == "root.rs" {
            let raw = shipped(&std::fs::read_to_string(&file).unwrap());
            let source = shipped(&code(&file));
            assert_eq!(
                (
                    store_public_functions(&raw),
                    ui_parameter_functions(&source),
                    root_forwarder_functions(&raw),
                ),
                (0, 0, 0),
                "root.rs should only declare submodules; put coordinator functions in src/root/<feature>.rs"
            );
            continue;
        }
        if !name.starts_with("root/") || name.ends_with("/tests.rs") {
            continue;
        }
        let raw = shipped(&std::fs::read_to_string(&file).unwrap());
        let source = shipped(&code(&file));
        found.insert(
            name,
            (
                store_public_functions(&raw),
                ui_parameter_functions(&source),
                root_forwarder_functions(&raw),
            ),
        );
    }
    let expected: BTreeMap<String, (usize, usize, usize)> = ROOT_FILE_LIMITS
        .iter()
        .map(|&(file, pub_fns, ui_fns, fwd_fns)| (file.to_owned(), (pub_fns, ui_fns, fwd_fns)))
        .collect();
    assert_eq!(
        found, expected,
        "root file (public_fns, ui_param_fns, forwarder_fns) counts changed; update ROOT_FILE_LIMITS with the exact counts"
    );
}

#[test]
fn window_stores_stays_in_shell_and_root() {
    let (root, files) = app_sources();
    let mut found = BTreeSet::new();
    for file in files {
        let name = file_name(&root, &file);
        if name.ends_with("/tests.rs")
            || name == "shell.rs"
            || name.starts_with("shell/")
            || name == "root.rs"
            || name.starts_with("root/")
            || name == "stores.rs"
            || name.starts_with("stores/")
        {
            continue;
        }
        let raw = shipped(&std::fs::read_to_string(&file).unwrap());
        if names_window_stores(&raw) {
            found.insert(name);
        }
    }
    let expected: BTreeSet<String> = WINDOW_STORES_OUTSIDE_SHELL_AND_ROOT
        .iter()
        .map(|file| (*file).to_owned())
        .collect();
    assert_eq!(
        found, expected,
        "files outside shell/, root/, and stores/ naming WindowStores changed; route cross-feature calls through root::* and shrink WINDOW_STORES_OUTSIDE_SHELL_AND_ROOT"
    );
}

#[test]
fn store_and_root_operation_edges_match_checked_in_list() {
    let (root, files) = app_sources();
    let mut found = BTreeSet::new();
    for file in files {
        let name = file_name(&root, &file);
        if name.ends_with("/tests.rs") {
            continue;
        }
        let raw = shipped(&std::fs::read_to_string(&file).unwrap());
        let source = shipped(&code(&file));
        found.extend(store_and_root_edges(&source, &raw, &name));
    }
    let expected: BTreeSet<_> = STORE_ROOT_OPERATION_EDGES
        .iter()
        .map(|(caller, op)| ((*caller).to_owned(), (*op).to_owned()))
        .collect();
    assert_eq!(
        found, expected,
        "store/root operation edges changed; document and justify every new edge in STORE_ROOT_OPERATION_EDGES"
    );
}

#[test]
fn external_signal_writes_only_shrink() {
    let (root, files) = app_sources();
    let mut actual: BTreeMap<&'static str, usize> =
        ALL_TREES.iter().map(|&tree| (tree, 0usize)).collect();
    for file in &files {
        let name = file_name(&root, file);
        if name.ends_with("/tests.rs") {
            continue;
        }
        *actual.entry(top_level_tree(&name)).or_default() +=
            external_signal_writes(&shipped(&code(file)));
    }
    assert_tree_limits(
        actual,
        EXTERNAL_SIGNAL_WRITE_LIMITS,
        "external signal writes (EXTERNAL_SIGNAL_WRITE_LIMITS)",
    );
}

#[test]
fn view_runtime_and_settings_refs_only_shrink() {
    let (root, files) = app_sources();
    let mut actual: BTreeMap<&'static str, usize> = FEATURE_TREES
        .into_iter()
        .chain(["shell"])
        .map(|tree| (tree, 0usize))
        .collect();
    for file in &files {
        let name = file_name(&root, file);
        if name.ends_with("/tests.rs") {
            continue;
        }
        if !(FEATURE_TREES
            .iter()
            .any(|t| name.starts_with(&format!("{t}/")))
            || name.starts_with("shell/"))
        {
            continue;
        }
        let source = shipped(&code(file));
        if is_drawing_file(&source) {
            *actual.entry(top_level_tree(&name)).or_default() +=
                page_runtime_or_settings_refs(&source, &name).len();
        }
    }
    assert_tree_limits(
        actual,
        VIEW_RUNTIME_SETTINGS_REF_LIMITS,
        "view runtime/settings refs (VIEW_RUNTIME_SETTINGS_REF_LIMITS)",
    );
}

#[test]
fn converted_store_detectors_catch_each_escape_hatch() {
    let (root, _) = app_sources();
    // struct_fields handles restricted visibility, multi-line types, and `->`.
    let fields = struct_fields(
        "pub(crate) struct S {\n\
            pub(in crate::ui) extra: bool,\n\
            pub multiline:\n\
                Signal<foo::Bar<fn() -> ()>>,\n\
            private: u32,\n\
        }\n",
        "pub(crate) struct S {",
    );
    assert_eq!(
        fields,
        BTreeSet::from([
            "extra".to_owned(),
            "multiline".to_owned(),
            "private".to_owned()
        ])
    );
    assert!(struct_fields("pub(crate) struct Empty {}", "pub(crate) struct Empty {").is_empty());
    // store_needs expands command-enum hook parameters to one counted need per variant.
    let enum_store = "pub(crate) enum Cmd { Alpha, Beta(u32), Gamma { x: bool } }\n\
                      pub(crate) struct DemoHooks { pub(crate) run: Rc<dyn Fn(Cmd)>, pub(crate) plain: Rc<dyn Fn()> }";
    assert_eq!(
        store_needs(enum_store, enum_store, "stores/demo.rs"),
        BTreeSet::from([
            "DemoHooks::plain".to_owned(),
            "DemoHooks::run::Alpha".to_owned(),
            "DemoHooks::run::Beta".to_owned(),
            "DemoHooks::run::Gamma".to_owned(),
        ])
    );
    // store_public_functions counts each variant of a local command-enum parameter.
    let cmd_store = "pub(crate) enum DemoCmd { Alpha, Beta(u32), Gamma { x: bool } }\n\
                     impl DemoStore {\n\
                         pub(crate) fn apply(&self, cmd: DemoCmd) {}\n\
                         pub(crate) fn open(&self) -> bool { false }\n\
                     }";
    assert_eq!(store_public_functions(cmd_store), 4);
    // owner_parameter_functions handles multi-line signatures, refs, and qualified paths.
    let owner_sample = "fn a(owner: Owner) {}\n\
                        fn b(\n    ui: &nsh_core::prelude::Owner,\n) {}\n\
                        fn c(f: fn(Owner)) {}\n\
                        fn d(x: usize) {}";
    assert_eq!(owner_parameter_functions(owner_sample), 2);
    // root_call_sites counts root::...(...) calls including multi-line and turbofish calls.
    let root_calls = "crate::root::chrome::mode(ui);\n\
                      root::shared::with_favorites::<bool>(\n    ui,\n    |_| true,\n);\n\
                      let _ = crate::root::chrome::ChromeCommand::ApplyLastPress;";
    assert_eq!(root_call_sites(root_calls), 2);
    // root_forwarder_functions counts store-lookup forwarders but not multi-store workflows.
    let root_sample = "pub(crate) fn fwd(owner: Owner) { if let Some(s) = store(owner) { s.open(); } }\n\
                       pub(crate) fn workflow(ui: Ui) { if let Some(s) = store(ui.owner) { crate::root::other::go(ui); s.open(); } }";
    assert_eq!(root_forwarder_functions(root_sample), 1);
    // visible_signal_fields catches multi-line fields, Memo, tuple structs, and getters.
    assert_eq!(
        visible_signal_fields(
            "pub(crate) open:\n    Signal<bool>,\n\
             pub(crate) count: Memo<usize>,\n\
             pub struct Wrap(pub(crate) Stored<u64>);\n\
             pub(crate) fn raw(&self) -> Signal<bool> { todo!() }\n\
             private: Signal<bool>,"
        )
        .len(),
        4
    );
    // generic_mutators catches Fn/FnMut/FnOnce with lifetimes, allows private helpers,
    // and catches page `.update(|...|)` and `RequestUi::update`.
    assert_eq!(
        generic_mutators(
            "fn private_helper(f: impl FnOnce(&mut State)) {}\n\
             pub(crate) fn edit<'a>(f: impl Fn(&'a mut State)) { RequestUi::update(x, f); }",
            false
        ),
        vec!["Fn(&mut ...)", "RequestUi::update"]
    );
    assert_eq!(
        generic_mutators("req.update(|s| s.open = true);", true),
        vec![".update(|...|)"]
    );
    // ambient_service_calls and page_runtime_or_settings_refs catch relative paths,
    // settings_wiring, iptv_settings, and ignore string literals.
    assert!(
        !ambient_service_calls("use super::wiring::settings_wiring::read;", "stores/vod.rs")
            .is_empty()
    );
    assert!(!ambient_service_calls("let _ = settings::flag(key);", "stores/vod.rs").is_empty());
    assert!(
        page_runtime_or_settings_refs("let label = \"Runtime Settings\";", "screens/p.rs")
            .is_empty()
    );
    assert!(
        !page_runtime_or_settings_refs("use iptv_settings::Settings;", "screens/p.rs").is_empty()
    );
    // sibling_feature_imports catches `super::` siblings, prefix collisions, and bare trees.
    let own = BTreeSet::from(["stores/vod_details.rs".to_owned()]);
    assert!(
        !sibling_feature_imports(
            &root,
            "vod_details",
            &own,
            "stores/vod_details.rs",
            "use super::vod::open;"
        )
        .is_empty()
    );
    assert!(
        !sibling_feature_imports(
            &root,
            "vod_details",
            &own,
            "stores/vod_details.rs",
            "use crate::stores::vod::open;"
        )
        .is_empty()
    );
    assert!(
        !sibling_feature_imports(
            &root,
            "vod_details",
            &own,
            "stores/vod_details.rs",
            "use crate::screens;"
        )
        .is_empty()
    );
    assert!(
        sibling_feature_imports(
            &root,
            "vod_details",
            &own,
            "stores/vod_details.rs",
            "use crate::stores::vod_details::helper;"
        )
        .is_empty()
    );
    // store_and_root_edges tracks operations through turbofish, records
    // `WindowStores::of(...).<field>` even after URL string literals, and excludes self-edges.
    assert_eq!(
        store_and_root_edges(
            "use crate::root::playback::tune; crate::stores::vod::load::<u32>();",
            "const URL: &str = \"https://example.test/\"; \
             let _ = crate::stores::window::WindowStores::of(owner).parental;",
            "screens/vod_view.rs"
        ),
        BTreeSet::from([
            (
                "screens/vod_view.rs".to_owned(),
                "root::playback::tune".to_owned()
            ),
            (
                "screens/vod_view.rs".to_owned(),
                "stores::vod::load".to_owned()
            ),
            (
                "screens/vod_view.rs".to_owned(),
                "stores::window::WindowStores.parental".to_owned()
            ),
        ])
    );
    assert!(
        store_and_root_edges(
            "use super::State;",
            "use super::State;",
            "stores/vod/sub.rs"
        )
        .is_empty()
    );
    // Check (7): names_window_stores catches WindowStores references and ignores comments/strings.
    assert!(!names_window_stores(
        "// WindowStores::of(owner)\nlet label = \"WindowStores\";"
    ));
    assert!(names_window_stores(
        "use crate::stores::window::WindowStores;"
    ));
    assert!(names_window_stores(
        "let s = WindowStores::of(owner).parental;"
    ));
    assert!(names_window_stores("fn take(s: WindowStores) {}"));
    // Check (8): store_public_functions counts pub / pub(...) functions with qualifiers
    // and ignores private functions, fn-pointer fields, comments, and strings.
    assert_eq!(
        store_public_functions(
            "pub(crate) struct S { pub(crate) cb: fn() -> bool }\n\
             // pub fn commented() {}\n\
             const DOC: &str = \"pub(crate) fn in_string() {}\";\n\
             impl S {\n\
                 pub fn one(&self) {}\n\
                 pub(crate) fn two(&self) {}\n\
                 pub(in crate::stores) async fn three(&self) {}\n\
                 pub(crate) const unsafe fn four() {}\n\
                 fn private(&self) {}\n\
             }"
        ),
        4
    );
    // is_drawing_file does not misclassify `settings::text(...)`.
    assert!(!is_drawing_file("let v = settings::text(key);"));
    assert!(is_drawing_file("let el = text(\"hello\");"));
    assert_eq!(
        external_signal_writes(
            "ui.screens.vod.update(|s| {}); self.open.set(true); screens.menu.set(None);"
        ),
        2
    );
    assert_eq!(top_level_tree("library_ui/custom_groups.rs"), "library_ui");
    assert_eq!(top_level_tree("root.rs"), "root");
    assert_eq!(top_level_tree("ui.rs"), "crate");
    // Needs by owner: catches *Hooks fields (including generic structs), raw closure args to
    // constructors (`new` / `with_*`, including generics, `where`, `mut`, and type aliases), and root::* calls.
    let hooks_src = r#"
        type ActionCb = Rc<dyn Fn()>;
        pub(crate) struct DemoHooks<'a> {
            pub(crate) on_play: &'a dyn Fn(),
            pub(crate) on_close: Rc<dyn Fn()>,
        }
        impl DemoStore {
            pub(crate) fn new<F: Fn(), G>(
                port: impl DemoPort,
                mut extra: F,
                aliased: ActionCb,
                deferred: G,
            ) -> Self
            where
                G: FnOnce(),
            {
                crate::root::live_tune::enforce(ui);
                todo!()
            }
            pub(crate) fn with_hook(self, hook: impl Fn()) -> Self {
                todo!()
            }
        }
    "#;
    assert_eq!(
        store_needs(hooks_src, hooks_src, "stores/demo.rs"),
        BTreeSet::from([
            "DemoHooks::on_close".to_owned(),
            "DemoHooks::on_play".to_owned(),
            "new::aliased".to_owned(),
            "new::deferred".to_owned(),
            "new::extra".to_owned(),
            "root::live_tune::enforce".to_owned(),
            "with_hook::hook".to_owned(),
        ])
    );
}
