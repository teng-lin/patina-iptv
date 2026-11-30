//! The Android release build is minified by R8 (`hosts/android/app/build.gradle.kts`).
//! Rust calls some host methods by name through JNI, with no Java caller R8
//! can see: without a keep rule, R8 removes or renames them and only the
//! store build breaks (`ExternalPlayerHost.available` and `released` once
//! did). Every static method an Android host file calls by name must have a
//! matching rule in `proguard-rules.pro`, in the block of the class whose
//! native methods that file exports.
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const HOST_PACKAGE: &str = "com.hantekllc.iptvrs.host";
const EXPORT_PREFIX: &str = "Java_com_hantekllc_iptvrs_host_";

fn rust_sources(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("source directory") {
        let path = entry.expect("source entry").path();
        if path.is_dir() {
            rust_sources(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

/// The one host class whose native methods `source` exports, if any.
fn exported_class(source: &str) -> Option<String> {
    let classes: BTreeSet<&str> = source
        .match_indices(EXPORT_PREFIX)
        .filter_map(|(at, _)| {
            let rest = &source[at + EXPORT_PREFIX.len()..];
            Some(rest.split_once('_')?.0)
        })
        .collect();
    assert!(
        classes.len() <= 1,
        "one JNI host class per Rust file, found {classes:?}"
    );
    classes.first().map(|class| class.to_string())
}

/// Java type names of one JNI type descriptor, as R8 rules spell them.
fn java_types(mut descriptor: &str) -> Vec<String> {
    let mut types = Vec::new();
    while !descriptor.is_empty() {
        let dimensions = descriptor.len() - descriptor.trim_start_matches('[').len();
        descriptor = &descriptor[dimensions..];
        let (name, rest) = match descriptor.as_bytes()[0] {
            b'L' => {
                let end = descriptor.find(';').expect("end of a class descriptor");
                (descriptor[1..end].replace('/', "."), &descriptor[end + 1..])
            }
            primitive => {
                let name = match primitive {
                    b'Z' => "boolean",
                    b'B' => "byte",
                    b'C' => "char",
                    b'S' => "short",
                    b'I' => "int",
                    b'J' => "long",
                    b'F' => "float",
                    b'D' => "double",
                    b'V' => "void",
                    other => panic!("unknown JNI type {}", other as char),
                };
                (name.to_string(), &descriptor[1..])
            }
        };
        types.push(name + &"[]".repeat(dimensions));
        descriptor = rest;
    }
    types
}

/// The keep-rule member line for `name` with JNI `signature`.
fn member(name: &str, signature: &str) -> String {
    let (parameters, returns) = signature[1..]
        .split_once(')')
        .expect("JNI method signature");
    let returns = java_types(returns).join("");
    format!(
        "static {returns} {name}({});",
        java_types(parameters).join(", ")
    )
}

/// Whether `body` (after the opening parenthesis) reads as a JNI method
/// signature: parameters, `)`, then a return type.
fn is_signature(body: &str) -> bool {
    body.split_once(')')
        .is_some_and(|(_, returns)| !returns.is_empty())
        && body
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "[;/$_)".contains(c))
}

/// `("name", "(…)…")` literal pairs of the static calls in `source`: an
/// instance `call_method` on a platform object needs no rule of ours.
fn static_calls(source: &str) -> Vec<(String, String)> {
    let mut calls = Vec::new();
    let mut rest = source;
    let mut offset = 0;
    while let Some(at) = rest.find('"') {
        let start = offset + at;
        let after = &source[start + 1..];
        let Some(end) = after.find('"') else { break };
        let name = &after[..end];
        let tail = after[end + 1..].trim_start();
        let next = start + 1 + end + 1;
        if !name.is_empty()
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && let Some(tail) = tail.strip_prefix(',')
            && let Some(signature) = tail.trim_start().strip_prefix("\"(")
            && let Some(close) = signature.find('"')
            && is_signature(&signature[..close])
        {
            let before = &source[..start];
            let instance = before.rfind("call_method(");
            let static_call = [before.rfind("call_static_method("), before.rfind("call(")]
                .into_iter()
                .flatten()
                .max();
            if static_call.is_some() && instance.is_none_or(|i| static_call > Some(i)) {
                calls.push((name.to_string(), format!("({}", &signature[..close])));
            }
        }
        offset = next;
        rest = &source[next..];
    }
    calls
}

/// The member lines of the keep rule block for `class`.
fn kept_members(rules: &str, class: &str) -> BTreeSet<String> {
    let header = format!("class {HOST_PACKAGE}.{class} {{");
    let (_, block) = rules
        .split_once(&header)
        .unwrap_or_else(|| panic!("no keep rule block for {HOST_PACKAGE}.{class}"));
    let (block, _) = block.split_once('}').expect("end of the keep rule block");
    block.lines().map(|line| line.trim().to_string()).collect()
}

#[test]
fn rust_jni_callbacks_survive_r8() {
    let crate_root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let rules_path = crate_root.join("../../hosts/android/app/proguard-rules.pro");
    let rules = std::fs::read_to_string(&rules_path).expect("proguard-rules.pro");
    let mut files = Vec::new();
    rust_sources(&crate_root.join("src"), &mut files);
    files.sort();
    let mut checked = 0;
    let mut missing = Vec::new();
    for file in files {
        let source = std::fs::read_to_string(&file).expect("Rust source");
        let Some(class) = exported_class(&source) else {
            continue;
        };
        let calls = static_calls(&source);
        if calls.is_empty() {
            continue;
        }
        let kept = kept_members(&rules, &class);
        for (name, signature) in calls {
            checked += 1;
            let line = member(&name, &signature);
            if !kept.contains(&line) {
                missing.push(format!("{class}: {line}"));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "add these to the keep rules in {}:\n{}",
        rules_path.display(),
        missing.join("\n")
    );
    // The scan found the callbacks: recording, casting, updates, external player.
    assert!(checked >= 15, "only {checked} JNI callbacks found");
}

#[test]
fn keep_rule_lines_spell_jni_signatures_as_java() {
    assert_eq!(
        member(
            "multicast",
            "()Landroid/net/wifi/WifiManager$MulticastLock;"
        ),
        "static android.net.wifi.WifiManager$MulticastLock multicast();"
    );
    assert_eq!(
        member("start", "(JLjava/lang/String;Ljava/lang/String;)Z"),
        "static boolean start(long, java.lang.String, java.lang.String);"
    );
    assert_eq!(
        member("saveCredential", "(Ljava/lang/String;[B)V"),
        "static void saveCredential(java.lang.String, byte[]);"
    );
    let source = r#"
        env.call_method(lock, "release", "()V", &[]);
        env.call_static_method(class, "release", "(J)V", &[]);
        call("available", "()Z");
        log("x", "(not a signature");
    "#;
    assert_eq!(
        static_calls(source),
        [
            ("release".to_string(), "(J)V".to_string()),
            ("available".to_string(), "()Z".to_string()),
        ]
    );
}
