//! Narrow boundary guard for Pilot 1 sound handoff:
//! - `root/player_windows.rs` must not depend on `multiview` or call back into `media`
//!   (via `crate::root::*`, `super::*`, or aliased imports).
//! - `WindowCommand` must not re-introduce raw `Close` or `Stop` variants that bypass handoff
//!   (handling tuple and struct variants properly via token balance).
//! - Shipped code outside `root/media.rs`, `root/player_windows.rs`, and
//!   `stores/player_windows.rs` must never reference `end_window` except via `media::end_window`
//!   (catching aliased imports, `super::player_windows::end_window`, and raw `store.end_window`).

use super::*;

fn player_windows_forbidden_refs(shipped_source: &str) -> Vec<String> {
    let mut hits = BTreeSet::new();
    for root in ["crate", "super", "self"] {
        for path in paths_from(shipped_source, root) {
            if path.iter().any(|&seg| seg == "multiview" || seg == "media") {
                hits.insert(format!("{root}::{}", path.join("::")));
            }
        }
    }
    for token in rust_tokens(shipped_source) {
        if token == "multiview" || token == "media" {
            hits.insert(token.to_owned());
        }
    }
    hits.into_iter().collect()
}

fn raw_window_end_commands(shipped_source: &str) -> Vec<String> {
    let toks = rust_tokens(shipped_source);
    let mut hits = Vec::new();
    let mut i = 0;
    while i + 2 < toks.len() {
        if toks[i] == "enum" && toks[i + 1] == "WindowCommand" {
            let Some(open) = (i + 2..toks.len()).find(|&k| toks[k] == "{") else {
                break;
            };
            let mut k = open + 1;
            let mut expect_variant = true;
            while k < toks.len() && toks[k] != "}" {
                match toks[k] {
                    "#" if toks.get(k + 1) == Some(&"[") => {
                        k = skip_balanced(&toks, k + 1, "[", "]");
                    }
                    "{" => {
                        k = skip_balanced(&toks, k, "{", "}");
                        expect_variant = false;
                    }
                    "(" => {
                        k = skip_balanced(&toks, k, "(", ")");
                        expect_variant = false;
                    }
                    "," => {
                        expect_variant = true;
                        k += 1;
                    }
                    ident if expect_variant && ident.chars().next().is_some_and(is_word) => {
                        if matches!(ident, "Close" | "Stop") {
                            hits.push(ident.to_owned());
                        }
                        expect_variant = false;
                        k += 1;
                    }
                    _ => {
                        k += 1;
                    }
                }
            }
            break;
        }
        i += 1;
    }
    hits
}

fn end_window_bypass_callers(files: &[(String, String)]) -> Vec<&str> {
    let mut bypasses = Vec::new();
    for (rel, raw) in files {
        if matches!(
            rel.as_str(),
            "root/media.rs" | "root/player_windows.rs" | "stores/player_windows.rs"
        ) {
            continue;
        }
        let code = shipped(raw);
        let toks = rust_tokens(&code);
        let has_bypass = toks.iter().enumerate().any(|(i, &tok)| {
            tok == "end_window" && !(i >= 2 && toks[i - 1] == "::" && toks[i - 2] == "media")
        });
        if has_bypass {
            bypasses.push(rel.as_str());
        }
    }
    bypasses
}

#[test]
fn player_windows_has_no_multiview_or_media_dependency() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let raw = std::fs::read_to_string(root.join("root/player_windows.rs")).unwrap();
    let code = shipped(&raw);
    let hits = player_windows_forbidden_refs(&code);
    assert!(
        hits.is_empty(),
        "root/player_windows.rs must not reference multiview or media: {hits:?}"
    );
}

#[test]
fn window_command_cannot_bypass_sound_handoff_with_raw_close_or_stop() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let raw = std::fs::read_to_string(root.join("stores/player_windows.rs")).unwrap();
    let code = shipped(&raw);
    let hits = raw_window_end_commands(&code);
    assert!(
        hits.is_empty(),
        "WindowCommand must not expose raw Close/Stop variants: {hits:?}"
    );
}

#[test]
fn only_root_media_calls_player_windows_end_window() {
    let (root, paths) = app_sources_at(Path::new(env!("CARGO_MANIFEST_DIR")));
    let files: Vec<(String, String)> = paths
        .into_iter()
        .map(|path| {
            let rel = file_name(&root, &path);
            let raw = std::fs::read_to_string(&path).unwrap();
            (rel, raw)
        })
        .collect();
    let bypasses = end_window_bypass_callers(&files);
    assert!(
        bypasses.is_empty(),
        "only root/media.rs may call player_windows::end_window or store.end_window: {bypasses:?}"
    );
}

#[test]
fn sound_handoff_guards_reject_deliberate_bypasses() {
    // Forbidden multiview / media refs including super::media, glob imports, and aliased imports.
    assert!(
        !player_windows_forbidden_refs("crate::root::multiview::tile_id_on(owner, 0);").is_empty()
    );
    assert!(!player_windows_forbidden_refs("super::media::end_window(owner, id, end);").is_empty());
    assert!(!player_windows_forbidden_refs("use super::media as m;").is_empty());
    assert!(
        !player_windows_forbidden_refs(
            "use super::*; fn bad(owner: Owner) { media::player_on(owner, 0); }"
        )
        .is_empty()
    );

    // Struct variants before Close/Stop must not truncate enum scanning.
    assert_eq!(
        raw_window_end_commands(
            "pub(crate) enum WindowCommand { Resize { width: u32, height: u32 }, Close(SessionId), Stop { id: SessionId } }"
        ),
        ["Close", "Stop"]
    );

    // Legitimate media::end_window is allowed; direct, aliased, and raw store calls are rejected.
    let fake_files = vec![
        (
            "playback/ok.rs".to_owned(),
            "fn ok(ui: Owner) { crate::root::media::end_window(ui, id, end); }".to_owned(),
        ),
        (
            "playback/direct.rs".to_owned(),
            "fn bad(ui: Owner) { crate::root::player_windows::end_window(ui, id, end, || fb, &|_| false); }".to_owned(),
        ),
        (
            "playback/aliased.rs".to_owned(),
            "use crate::root::player_windows::end_window as raw_end;\nfn bad(ui: Owner) { raw_end(ui, id, end, || fb, &|_| false); }".to_owned(),
        ),
        (
            "playback/raw_store.rs".to_owned(),
            "fn bad(store: PlayerWindowsStore) { store.end_window(id, end, fb, &|_| false); }".to_owned(),
        ),
        (
            "playback/url_before_raw_store.rs".to_owned(),
            "let url = \"https://example.test\";\nfn bad(store: PlayerWindowsStore) { store.end_window(id, end, fb, &|_| false); }".to_owned(),
        ),
    ];
    assert_eq!(
        end_window_bypass_callers(&fake_files),
        [
            "playback/direct.rs",
            "playback/aliased.rs",
            "playback/raw_store.rs",
            "playback/url_before_raw_store.rs",
        ]
    );
}
