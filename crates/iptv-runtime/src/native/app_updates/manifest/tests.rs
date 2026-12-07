//! Synthetic keys and signatures only: tools/ci/test-sign-update-manifest.py
//! writes these fixtures with the release signer and checks they stay so.
use super::*;
use std::time::Duration;

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/update-manifest")
            .join(name),
    )
    .unwrap()
}

fn keys() -> Keys {
    Keys::parse(std::str::from_utf8(&fixture("keys.txt")).unwrap()).unwrap()
}

#[test]
fn the_release_signer_s_signature_verifies_with_its_trusted_comment() {
    let release = verify(
        &keys(),
        &fixture("9.8.7.json"),
        &fixture("9.8.7.json.minisig"),
        Channel::Stable,
    )
    .unwrap();
    assert_eq!(release["version"], "9.8.7");
    // A planned rotation: the listed successor key signs the next release.
    let release = verify(
        &keys(),
        &fixture("9.8.8.json"),
        &fixture("9.8.8.json.minisig"),
        Channel::Stable,
    )
    .unwrap();
    assert_eq!(release["version"], "9.8.8");
}

#[test]
fn every_wrong_signature_is_rejected() {
    let manifest = fixture("9.8.7.json");
    for signature in [
        "9.8.7.legacy.minisig",
        "9.8.7.other-version.minisig",
        "9.8.7.other-purpose.minisig",
        "9.8.7.unknown-key.minisig",
        "9.8.8.json.minisig",
    ] {
        assert_eq!(
            verify(&keys(), &manifest, &fixture(signature), Channel::Stable),
            Err(Failure::Rejected),
            "{signature}"
        );
    }
    let signature = fixture("9.8.7.json.minisig");
    // The current key alone cannot verify what its successor signed.
    let current = Keys::parse(
        std::str::from_utf8(&fixture("keys.txt"))
            .unwrap()
            .lines()
            .take(2)
            .collect::<Vec<_>>()
            .join("\n")
            .as_str(),
    )
    .unwrap();
    assert_eq!(current.0.len(), 1);
    assert_eq!(
        verify(
            &current,
            &fixture("9.8.8.json"),
            &fixture("9.8.8.json.minisig"),
            Channel::Stable,
        ),
        Err(Failure::Rejected)
    );
    assert_eq!(
        verify(&Keys::default(), &manifest, &signature, Channel::Stable),
        Err(Failure::Rejected)
    );
    // One changed byte of the manifest, or a changed package digest.
    let mut tampered = manifest.clone();
    let at = tampered.iter().position(|&b| b == b'9').unwrap();
    tampered[at] = b'8';
    assert_eq!(
        verify(&keys(), &tampered, &signature, Channel::Stable),
        Err(Failure::Rejected)
    );
    let digest = String::from_utf8(manifest.clone()).unwrap().replace(
        "b3cc0475bb78a5026098858e9889acf666d31062d513d303314eca31d36e72f2",
        &"0".repeat(64),
    );
    assert_eq!(
        verify(&keys(), digest.as_bytes(), &signature, Channel::Stable),
        Err(Failure::Rejected)
    );
    // An edited trusted comment breaks the global signature.
    let edited = String::from_utf8(signature.clone())
        .unwrap()
        .replace("v1 9.8.7", "v1 9.9.9");
    assert_eq!(
        verify(&keys(), &manifest, edited.as_bytes(), Channel::Stable),
        Err(Failure::Rejected)
    );
    for garbage in [&b""[..], b"untrusted comment: x\n", &[0xff, 0xfe]] {
        assert_eq!(
            verify(&keys(), &manifest, garbage, Channel::Stable),
            Err(Failure::Rejected)
        );
    }
}

#[test]
fn key_lists_hold_at_most_the_current_key_and_its_successor() {
    let text = String::from_utf8(fixture("keys.txt")).unwrap();
    assert_eq!(keys().0.len(), 2);
    assert!(Keys::parse("# no key yet\n\n").unwrap().is_empty());
    let line = text.lines().nth(1).unwrap();
    assert!(Keys::parse(&format!("{line}\n{line}\n{line}\n")).is_none());
    assert!(Keys::parse("RWQ=\n").is_none());
    // The committed list must parse: an unreadable one would turn
    // verification off rather than fail the build.
    assert!(Keys::parse(EMBEDDED).is_some());
}

#[test]
fn the_floor_refuses_an_older_manifest_and_survives_a_restart() {
    let directory = tempfile::tempdir().unwrap();
    let profile = directory.path().join("profile");
    let floor = floor_path(&profile, Channel::Stable);
    assert_eq!(read_floor(&floor, Channel::Stable), None);
    assert!(accept(&floor, "9.8.7", Channel::Stable).unwrap());
    assert_eq!(
        read_floor(&floor, Channel::Stable),
        super::super::selection::version("9.8.7")
    );
    // The same release is offered again on the next check.
    assert!(accept(&floor, "9.8.7", Channel::Stable).unwrap());
    assert!(accept(&floor, "9.10.0", Channel::Stable).unwrap());
    // A replay of an older, still-newer-than-installed release.
    assert!(!accept(&floor, "9.8.8", Channel::Stable).unwrap());
    assert_eq!(
        read_floor(&floor, Channel::Stable),
        super::super::selection::version("9.10.0")
    );
    assert!(accept(&floor, "not.a.version", Channel::Stable).is_err());
    assert!(accept(&floor, "9.10.1-beta.1", Channel::Stable).is_err());
    // A damaged record is no floor rather than a permanent refusal.
    std::fs::write(&floor, b"{").unwrap();
    assert!(accept(&floor, "9.8.7", Channel::Stable).unwrap());
    assert_eq!(
        read_floor(&floor, Channel::Stable),
        super::super::selection::version("9.8.7")
    );
    // It lives beside the profile, outside anything a library restore replaces,
    // with the update schedule (`state::path`).
    assert_eq!(
        floor,
        crate::storage::sibling(&profile, "app-update").join("accepted.json")
    );
    assert!(!floor.starts_with(&profile));

    // Beta uses an independent floor file so opting out to stable never trips
    // rollback rejection against an older stable release.
    let beta_floor = floor_path(&profile, Channel::Beta);
    assert_eq!(
        beta_floor,
        crate::storage::sibling(&profile, "app-update").join("accepted-beta.json")
    );
    assert!(accept(&beta_floor, "9.9.0-beta.1", Channel::Beta).unwrap());
    assert!(accept(&beta_floor, "9.9.0-beta.2", Channel::Beta).unwrap());
    assert!(!accept(&beta_floor, "9.9.0-beta.1", Channel::Beta).unwrap());
    // Graduating from beta to stable advances the beta floor cleanly.
    assert!(accept(&beta_floor, "9.9.0", Channel::Beta).unwrap());
    assert!(!accept(&beta_floor, "9.9.0-beta.2", Channel::Beta).unwrap());
    // Stable floor remains unaffected by beta history.
    assert!(accept(&floor, "9.8.7", Channel::Stable).unwrap());
}

fn responses(manifest: Vec<u8>, signature: Option<Vec<u8>>) -> Vec<(u16, Vec<u8>, Duration)> {
    let mut responses = vec![(200, manifest, Duration::ZERO)];
    responses.push(match signature {
        Some(signature) => (200, signature, Duration::ZERO),
        None => (404, Vec::new(), Duration::ZERO),
    });
    responses
}

async fn fetch(
    responses: Vec<(u16, Vec<u8>, Duration)>,
    floor: &Path,
) -> (Result<Value, Failure>, Vec<String>) {
    let (endpoint, server) = super::super::github::tests::serve(responses);
    let result = fetch_latest(&endpoint, false, &keys(), floor).await;
    let requests = tokio::task::spawn_blocking(move || server.join().unwrap())
        .await
        .unwrap();
    (result, requests)
}

#[tokio::test]
async fn fetches_the_latest_manifest_then_the_signature_of_the_tag_it_names() {
    let directory = tempfile::tempdir().unwrap();
    let floor = directory.path().join("accepted.json");
    let (result, requests) = fetch(
        responses(fixture("9.8.8.json"), Some(fixture("9.8.8.json.minisig"))),
        &floor,
    )
    .await;
    assert_eq!(result.unwrap()["version"], "9.8.8");
    assert!(requests[0].starts_with("GET /releases/latest/download/update.json "));
    assert!(requests[1].starts_with("GET /releases/download/v9.8.8/update.json.minisig "));
    for request in &requests {
        let request = request.to_lowercase();
        assert!(!request.contains("authorization:") && !request.contains("cookie:"));
    }
    // An older genuine manifest replayed after a newer one was accepted.
    let (result, _) = fetch(
        responses(fixture("9.8.7.json"), Some(fixture("9.8.7.json.minisig"))),
        &floor,
    )
    .await;
    assert_eq!(result, Err(Failure::Rejected));
}

#[tokio::test]
async fn a_missing_manifest_is_unreachable_but_a_missing_or_bad_signature_is_rejected() {
    let directory = tempfile::tempdir().unwrap();
    let floor = directory.path().join("accepted.json");
    let (result, requests) = fetch(vec![(404, Vec::new(), Duration::ZERO)], &floor).await;
    assert_eq!(result, Err(Failure::Unreachable));
    assert_eq!(requests.len(), 1);
    let (result, _) = fetch(vec![(503, Vec::new(), Duration::ZERO)], &floor).await;
    assert_eq!(result, Err(Failure::Unreachable));
    let (result, _) = fetch(responses(fixture("9.8.7.json"), None), &floor).await;
    assert_eq!(result, Err(Failure::Rejected));
    let (result, _) = fetch(
        responses(
            fixture("9.8.7.json"),
            Some(fixture("9.8.7.other-version.minisig")),
        ),
        &floor,
    )
    .await;
    assert_eq!(result, Err(Failure::Rejected));
    // An oversized manifest is refused before it is parsed.
    let (result, _) = fetch(
        vec![(200, vec![b' '; MAX_MANIFEST + 1], Duration::ZERO)],
        &floor,
    )
    .await;
    assert_eq!(result, Err(Failure::Rejected));
    // A tag that is not a release version never names a signature URL.
    let (result, requests) = fetch(
        vec![(200, br#"{"tag":"../../x"}"#.to_vec(), Duration::ZERO)],
        &floor,
    )
    .await;
    assert_eq!(result, Err(Failure::Rejected));
    assert_eq!(requests.len(), 1);
    // Nothing rejected moved the floor.
    assert_eq!(read_floor(&floor, Channel::Stable), None);
}

#[cfg(unix)]
#[tokio::test]
async fn a_floor_that_cannot_be_recorded_is_an_error_not_a_fallback() {
    use std::os::unix::fs::PermissionsExt;
    let directory = tempfile::tempdir().unwrap();
    let locked = directory.path().join("locked");
    std::fs::create_dir(&locked).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).unwrap();
    if std::fs::write(locked.join("probe"), b"").is_ok() {
        return; // Running as root: permissions cannot make the directory read-only.
    }
    let (result, _) = fetch(
        responses(fixture("9.8.7.json"), Some(fixture("9.8.7.json.minisig"))),
        &locked.join("accepted.json"),
    )
    .await;
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(result, Err(Failure::Rejected));
}

#[tokio::test]
async fn redirects_may_reach_only_github_s_release_hosts() {
    let directory = tempfile::tempdir().unwrap();
    let floor = directory.path().join("accepted.json");
    // The fixture's own host stands in for GitHub's asset host.
    let (result, requests) = fetch(
        vec![
            (302, b"/asset/update.json".to_vec(), Duration::ZERO),
            (200, fixture("9.8.7.json"), Duration::ZERO),
            (200, fixture("9.8.7.json.minisig"), Duration::ZERO),
        ],
        &floor,
    )
    .await;
    assert_eq!(result.unwrap()["version"], "9.8.7");
    assert!(requests[1].starts_with("GET /asset/update.json "));
    // Anywhere else is refused before it is contacted, and is no fallback.
    let (result, requests) = fetch(
        vec![(
            302,
            b"http://localhost:9/update.json".to_vec(),
            Duration::ZERO,
        )],
        &floor,
    )
    .await;
    assert_eq!(result, Err(Failure::Rejected));
    assert_eq!(requests.len(), 1);
}

#[test]
fn a_concurrent_check_cannot_lower_the_floor() {
    use std::sync::mpsc;
    let directory = tempfile::tempdir().unwrap();
    let floor = directory.path().join("accepted.json");
    assert!(accept(&floor, "9.8.7", Channel::Stable).unwrap());
    // Another process holds the lock while it records a newer version.
    let held = std::fs::File::options()
        .read(true)
        .write(true)
        .open(floor.with_extension("lock"))
        .unwrap();
    held.lock().unwrap();
    let (done, finished) = mpsc::channel();
    let waiting = floor.clone();
    let worker = std::thread::spawn(move || {
        let result = accept(&waiting, "9.8.8", Channel::Stable);
        done.send(()).unwrap();
        result
    });
    assert!(
        finished.recv_timeout(Duration::from_millis(200)).is_err(),
        "a check waits for the lock before reading the floor"
    );
    std::fs::write(&floor, br#"{"schema":1,"version":"9.9.0"}"#).unwrap();
    held.unlock().unwrap();
    // It read the floor only after the lock: 9.8.8 is now a replay.
    assert!(!worker.join().unwrap().unwrap());
    assert_eq!(
        read_floor(&floor, Channel::Stable),
        super::super::selection::version("9.9.0")
    );
}

#[tokio::test]
async fn fetch_tag_verifies_beta_manifest_and_enforces_channel_and_tag_matching() {
    let directory = tempfile::tempdir().unwrap();
    let beta_floor = directory.path().join("accepted-beta.json");
    let stable_floor = directory.path().join("accepted.json");

    // Stable channel refuses a signed beta manifest outright.
    assert_eq!(
        verify(
            &keys(),
            &fixture("9.9.0-beta.1.json"),
            &fixture("9.9.0-beta.1.json.minisig"),
            Channel::Stable,
        ),
        Err(Failure::Rejected)
    );
    // Beta channel verifies the signed beta manifest.
    let verified = verify(
        &keys(),
        &fixture("9.9.0-beta.1.json"),
        &fixture("9.9.0-beta.1.json.minisig"),
        Channel::Beta,
    )
    .unwrap();
    assert_eq!(verified["version"], "9.9.0-beta.1");

    // Wrong-channel or malformed tag is rejected before any HTTP request.
    assert_eq!(
        fetch_tag(
            "http://127.0.0.1:9/releases",
            false,
            "v9.9.0-beta.1",
            &keys(),
            &stable_floor,
            Channel::Stable,
        )
        .await,
        Err(Failure::Rejected)
    );
    assert_eq!(
        fetch_tag(
            "http://127.0.0.1:9/releases",
            false,
            "../../etc/passwd",
            &keys(),
            &beta_floor,
            Channel::Beta,
        )
        .await,
        Err(Failure::Rejected)
    );

    // Happy path: fetch_tag fetches manifest and signature for v9.9.0-beta.1.
    let (endpoint, server) = super::super::github::tests::serve(responses(
        fixture("9.9.0-beta.1.json"),
        Some(fixture("9.9.0-beta.1.json.minisig")),
    ));
    let result = fetch_tag(
        &endpoint,
        false,
        "v9.9.0-beta.1",
        &keys(),
        &beta_floor,
        Channel::Beta,
    )
    .await
    .unwrap();
    let requests = tokio::task::spawn_blocking(move || server.join().unwrap())
        .await
        .unwrap();
    assert_eq!(result["version"], "9.9.0-beta.1");
    assert!(requests[0].starts_with("GET /releases/download/v9.9.0-beta.1/update.json "));
    assert!(requests[1].starts_with("GET /releases/download/v9.9.0-beta.1/update.json.minisig "));

    // 404 manifest returns Failure::Unreachable (falls back to API notes).
    let (endpoint, server) =
        super::super::github::tests::serve(vec![(404, Vec::new(), Duration::ZERO)]);
    let result = fetch_tag(
        &endpoint,
        false,
        "v9.9.0-beta.2",
        &keys(),
        &beta_floor,
        Channel::Beta,
    )
    .await;
    let _ = tokio::task::spawn_blocking(move || server.join().unwrap())
        .await
        .unwrap();
    assert_eq!(result, Err(Failure::Unreachable));

    // Tag substitution (requested v9.9.0-beta.2, server serves signed v9.9.0-beta.1) is rejected.
    let (endpoint, server) = super::super::github::tests::serve(responses(
        fixture("9.9.0-beta.1.json"),
        Some(fixture("9.9.0-beta.1.json.minisig")),
    ));
    let result = fetch_tag(
        &endpoint,
        false,
        "v9.9.0-beta.2",
        &keys(),
        &beta_floor,
        Channel::Beta,
    )
    .await;
    let _ = tokio::task::spawn_blocking(move || server.join().unwrap())
        .await
        .unwrap();
    assert_eq!(result, Err(Failure::Rejected));
}
