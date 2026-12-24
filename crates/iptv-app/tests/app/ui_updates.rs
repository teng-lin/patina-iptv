//! Signed UI updates (`mixed/ui-updates.md`): after every failure the next
//! launch runs a verified, compatible UI. Launches go through the desktop
//! host's own selection and NSH's, with generated keys and packages.
//!
//! A verdict is a call on the trial and each launch reads what the one
//! before left on disk, so nothing here waits, except the download, which
//! runs in a process of its own to be killed.

use std::{
    fs,
    io::{BufRead as _, BufReader, Write as _},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    time::Duration,
};

use iptv_app::ui_updates::{HEALTHY, Selected, TRUST, TRUST_BACKUP, TRUST_STATE, select};
use nsh_engine::{
    AppError, AppErrorKind, Bundle, Engine, EngineConfig, Trial,
    updates::{CURRENT, NEXT, TRYING, updates_dir, verify_download},
};
use nsh_package::{App, Certificate, Contents, SecretKey, TrustStore, build, certify};

const ID: &str = "com.patina.ui.desktop.vtest";
const SHIPPED: u64 = 1;

/// What ends a trial.
type Verdict = fn(&dyn Trial);
/// The paths a feed serves, with their content.
type FeedFiles = Vec<(String, Vec<u8>)>;

struct Channel {
    root: SecretKey,
    release: SecretKey,
    cert: Certificate,
    support: tempfile::TempDir,
    dir: PathBuf,
    shipped: u64,
    /// The feed and its public key.
    feed: (String, String),
}

/// What a launch chose, before its trial (if any) got a verdict.
struct Launch {
    build: Option<u64>,
    trial: Option<Arc<dyn Trial>>,
    offers_updates: bool,
}

impl Channel {
    fn new() -> Self {
        let root = SecretKey::generate().unwrap();
        let release = SecretKey::generate().unwrap();
        let support = tempfile::tempdir().unwrap();
        let dir = updates_dir(support.path(), ID);
        fs::create_dir_all(&dir).unwrap();
        Self {
            cert: certify(&root, &release.public(), &["*".into()], 0, u64::MAX),
            feed: (
                "https://example.invalid/latest.json".into(),
                root.public().to_base64(),
            ),
            root,
            release,
            support,
            dir,
            shipped: SHIPPED,
        }
    }

    /// A channel whose viewer already updated to `build`.
    fn updated_to(build: u64) -> Self {
        let channel = Self::new();
        channel.update(build);
        channel
    }

    fn update(&self, build: u64) {
        self.put(NEXT, &self.package(build));
        self.launch().trial.expect("on trial").healthy();
        assert_eq!(self.launch().build, Some(build));
    }

    fn contents(&self, build: u64) -> Contents {
        Contents {
            app: App {
                id: ID.into(),
                name: "Patina".into(),
                version: format!("1.0.{build}"),
                build,
            },
            capabilities: None,
            source: format!("globalThis.build = {build};"),
            bytecode: None,
            source_map: None,
            assets: vec![("build.txt".into(), build.to_string().into_bytes())],
            min_runtime: None,
        }
    }

    fn sign(&self, contents: &Contents) -> Vec<u8> {
        build(contents, &self.release, &self.cert).unwrap()
    }

    fn package(&self, build: u64) -> Vec<u8> {
        self.sign(&self.contents(build))
    }

    /// A package as a later signer makes it: this one refuses to.
    fn for_a_newer_runtime(&self, build: u64) -> Vec<u8> {
        use base64::Engine as _;
        let mut package = self.package(build);
        package.truncate(package.len() - 64);
        let mine = format!(r#""minRuntime":"{}""#, nsh_package::RUNTIME_VERSION);
        let newer = mine.replacen(":\"0", ":\"9", 1);
        assert_ne!(mine, newer);
        let at = package
            .windows(mine.len())
            .position(|bytes| bytes == mine.as_bytes())
            .unwrap();
        package[at..at + mine.len()].copy_from_slice(newer.as_bytes());
        let seed = base64::engine::general_purpose::STANDARD
            .decode(self.release.to_base64().trim())
            .unwrap();
        let key = ring::signature::Ed25519KeyPair::from_seed_unchecked(&seed).unwrap();
        let hash = ring::digest::digest(&ring::digest::SHA256, &package);
        package.extend_from_slice(
            key.sign(&[b"nsh-package-v1\0", hash.as_ref()].concat())
                .as_ref(),
        );
        package
    }

    fn put(&self, name: &str, bytes: &[u8]) {
        fs::write(self.dir.join(name), bytes).unwrap();
    }

    fn has(&self, name: &str) -> bool {
        self.dir.join(name).exists()
    }

    fn state(&self, store: &str) -> PathBuf {
        self.dir.join(store).join(TRUST_STATE)
    }

    fn accepted(&self, store: &str) -> Option<u64> {
        TrustStore::open(self.dir.join(store))
            .unwrap()
            .accepted_build(ID)
    }

    fn config(&self) -> Vec<u8> {
        serde_json::json!({
            "id": ID, "version": "1.0.0", "build": self.shipped, "url": self.feed.0,
            "publicKey": self.feed.1, "packages": { "roots": [self.root.public().to_base64()] },
        })
        .to_string()
        .into_bytes()
    }

    fn select(&self, shown: fn() -> bool) -> Selected {
        let shipped = Bundle::source("0;".into()).with_app_id(Some(ID));
        select(shipped, &self.config(), self.support.path(), shown)
    }

    fn launch(&self) -> Launch {
        self.launch_showing(|| true)
    }

    fn launch_showing(&self, shown: fn() -> bool) -> Launch {
        let mut selected = self.select(shown);
        let build = selected
            .bundle
            .package
            .as_ref()
            .map(|package| package.build);
        // Its own assets come with it, and only then.
        assert_eq!(
            selected
                .assets
                .map(|assets| fs::read_to_string(assets.join("build.txt")).unwrap()),
            build.map(|build| build.to_string())
        );
        Launch {
            build,
            trial: selected.bundle.trial.take(),
            offers_updates: selected.bundle.updater_config.is_some(),
        }
    }

    /// Whether the updater would keep a download of `build`.
    fn takes(&self, build: u64) -> bool {
        let file = self.support.path().join("download");
        fs::write(&file, self.package(build)).unwrap();
        let roots = [self.root.public().to_base64()];
        verify_download(&file, &self.dir, ID, &roots, self.shipped).is_ok()
    }

    /// Build `build` runs, off trial, and older ones stay refused.
    #[track_caller]
    fn assert_settled_on(&self, build: u64) {
        let launch = self.launch();
        assert_eq!(launch.build, Some(build));
        assert!(launch.trial.is_none(), "build {build} is installed");
        assert_eq!(self.accepted(TRUST), Some(build));
        assert_eq!(self.accepted(TRUST_BACKUP), Some(build));
        assert!(!self.has(HEALTHY) && !self.has(TRYING) && !self.has(NEXT));
        assert!(!self.takes(build - 1), "rollback protection is kept");
        assert!(self.takes(build + 1), "updates still work");
    }
}

fn fatal() -> AppError {
    AppError::new(AppErrorKind::Load, "Error: boom")
}

/// Makes writing `path` fail on every platform and for every user.
fn block(path: PathBuf) -> impl FnOnce() {
    fs::create_dir_all(&path).unwrap();
    move || fs::remove_dir(path).unwrap()
}

#[test]
fn a_healthy_update_is_installed_and_older_builds_stay_refused() {
    let channel = Channel::updated_to(2);
    channel.assert_settled_on(2);
    channel.update(3);
    channel.assert_settled_on(3);
    channel.put(NEXT, &channel.package(2));
    channel.assert_settled_on(3);
}

#[test]
fn a_failed_trust_write_keeps_the_running_ui_and_finishes_later() {
    // Either write can fail: the copy's, before anything changed, or the
    // state's own, once the package is installed.
    for (store, file, meanwhile) in [
        (TRUST_BACKUP, "nsh-trust.json.part", 2),
        (TRUST, "nsh-trust.json.tmp", 3),
    ] {
        let channel = Channel::updated_to(2);
        channel.put(NEXT, &channel.package(3));
        let trial = channel.launch().trial.unwrap();
        let unblock = block(channel.dir.join(store).join(file));
        trial.healthy();
        assert_eq!(
            channel.accepted(TRUST),
            Some(2),
            "{store}: the write failed"
        );
        // It still fails at the next launch.
        assert_eq!(channel.launch().build, Some(meanwhile), "{store}");
        assert_eq!(
            channel.accepted(TRUST),
            Some(2),
            "{store}: the write failed"
        );
        unblock();
        channel.assert_settled_on(3);
    }
}

#[test]
fn a_promotion_cut_short_at_any_step_is_finished_at_the_next_launch() {
    // What is on disk after each step, when the process ends there.
    let mark = |channel: &Channel| {
        fs::rename(channel.dir.join(TRYING), channel.dir.join(HEALTHY)).unwrap();
    };
    let back_up = |channel: &Channel| {
        let mut trust = TrustStore::open(channel.dir.join(TRUST_BACKUP)).unwrap();
        trust.add_root(channel.root.public());
        let package = trust
            .verify(&channel.package_on_disk(), nsh_engine::BYTECODE_VERSION)
            .unwrap();
        trust.accept(&package).unwrap();
    };
    let install = |channel: &Channel| {
        fs::rename(channel.dir.join(HEALTHY), channel.dir.join(CURRENT)).unwrap();
    };
    let steps: [&dyn Fn(&Channel); 3] = [&mark, &back_up, &install];
    for done in 1..=steps.len() {
        let channel = Channel::updated_to(2);
        channel.put(NEXT, &channel.package(3));
        assert_eq!(channel.launch().build, Some(3));
        for step in &steps[..done] {
            step(&channel);
        }
        assert_eq!(channel.accepted(TRUST), Some(2), "cut short after {done}");
        channel.assert_settled_on(3);
    }
}

impl Channel {
    fn package_on_disk(&self) -> Vec<u8> {
        fs::read(self.dir.join(HEALTHY)).unwrap()
    }
}

#[test]
fn a_rename_that_keeps_failing_is_retried_and_never_blocks_a_launch() {
    let channel = Channel::new();
    channel.put(NEXT, &channel.package(2));
    let trial = channel.launch().trial.unwrap();
    // A file cannot replace a directory.
    let unblock = block(channel.dir.join(CURRENT));
    trial.healthy();
    assert_eq!(channel.launch().build, None, "the embedded UI");
    assert!(channel.has(HEALTHY), "the healthy package is kept");
    unblock();
    channel.assert_settled_on(2);
}

#[test]
fn a_damaged_trust_state_is_restored_with_its_accepted_build() {
    for damage in [Some(&b""[..]), Some(b"{\n  \"revoc"), Some(&[0; 64]), None] {
        let channel = Channel::updated_to(2);
        channel.update(3);
        match damage {
            Some(bytes) => fs::write(channel.state(TRUST), bytes).unwrap(),
            None => fs::remove_file(channel.state(TRUST)).unwrap(),
        }
        // A replayed older build must not get in through the damage.
        channel.put(NEXT, &channel.package(2));
        channel.assert_settled_on(3);
    }
}

#[test]
fn a_damaged_copy_of_the_trust_state_is_written_again() {
    let channel = Channel::updated_to(2);
    fs::write(channel.state(TRUST_BACKUP), b"").unwrap();
    channel.assert_settled_on(2);
}

#[test]
fn trust_lost_with_its_copy_runs_the_embedded_ui_and_resets_nothing() {
    let channel = Channel::updated_to(3);
    fs::write(channel.state(TRUST), b"").unwrap();
    fs::write(channel.state(TRUST_BACKUP), b"").unwrap();
    channel.put(NEXT, &channel.package(2));
    for _ in 0..2 {
        let launch = channel.launch();
        assert_eq!(launch.build, None);
        assert!(!launch.offers_updates, "every download would be refused");
        assert_eq!(fs::read(channel.state(TRUST)).unwrap(), b"");
        assert!(channel.has(CURRENT));
    }
}

#[test]
fn incompatible_packages_never_replace_the_running_ui() {
    let channel = Channel::updated_to(3);
    let other = Channel::new();
    let mut tampered = channel.package(4);
    let middle = tampered.len() / 2;
    tampered[middle] ^= 1;
    let mut contents = channel.contents(4);
    contents.app.id = "com.patina.ui.desktop.vother".into();
    let contract = channel.sign(&contents);
    let runtime = channel.for_a_newer_runtime(4);
    // Refused for its runtime, not for a bad signature.
    let mut trust = TrustStore::new();
    trust.add_root(channel.root.public());
    let refused = trust.verify(&runtime, nsh_engine::BYTECODE_VERSION);
    assert!(matches!(
        refused,
        Err(nsh_package::Error::RuntimeTooOld { .. })
    ));
    let whole = channel.package(4);
    for (what, bytes) in [
        ("another UI contract", contract.as_slice()),
        ("a newer runtime", &runtime),
        ("another root", &other.package(4)),
        ("tampered", &tampered),
        ("half a file", &whole[..whole.len() / 2]),
        ("an older build", &channel.package(2)),
    ] {
        // As a download, and as what an interrupted promotion left.
        for name in [NEXT, HEALTHY] {
            channel.put(name, bytes);
            assert_eq!(channel.launch().build, Some(3), "{what} as {name}");
            assert!(!channel.has(name), "{what} as {name} is deleted");
        }
    }
    channel.assert_settled_on(3);
}

#[test]
fn a_newer_app_runs_its_own_ui_over_older_packages() {
    let mut channel = Channel::updated_to(2);
    channel.put(HEALTHY, &channel.package(3));
    channel.shipped = 5;
    let launch = channel.launch();
    assert_eq!(launch.build, None);
    assert!(launch.offers_updates);
    assert!(!channel.has(HEALTHY) && !channel.has(CURRENT));
    channel.update(6);
}

#[test]
fn a_bad_trial_goes_back_to_the_installed_ui() {
    // The process died, the UI failed, or it never showed anything.
    let verdicts: [(&str, Verdict); 3] = [
        ("died", |_| {}),
        ("failed", |trial| {
            trial.failed(&fatal());
            trial.healthy();
        }),
        ("blank", |trial| trial.healthy()),
    ];
    for (what, verdict) in verdicts {
        let channel = Channel::updated_to(2);
        channel.put(NEXT, &channel.package(3));
        let launch = channel.launch_showing(|| false);
        assert_eq!(launch.build, Some(3), "{what}");
        verdict(&*launch.trial.unwrap());
        channel.assert_settled_on(2);
        // The same build is offered again and may prove itself.
        assert!(channel.takes(3), "{what}");
        channel.update(3);
    }
}

#[test]
fn a_failed_trial_of_the_accepted_build_is_not_taken_for_a_promotion() {
    let channel = Channel::updated_to(3);
    // The installed package is lost and downloaded again, then crashes. Its
    // build equals the accepted one, as after an interrupted promotion.
    fs::remove_file(channel.dir.join(CURRENT)).unwrap();
    channel.put(NEXT, &channel.package(3));
    assert_eq!(channel.launch().build, Some(3));
    assert_eq!(channel.launch().build, None, "the embedded UI");
    channel.update(4);
}

/// Runs `ui` to a deliberate quit, as the desktop host does.
fn run_and_quit(channel: &Channel, ui: &str, registry: nsh_core::element::Registry) {
    let mut contents = channel.contents(3);
    contents.source = ui.into();
    channel.put(NEXT, &channel.sign(&contents));
    let selected = channel.select(iptv_app::mixed::root_mounted);
    assert!(selected.bundle.trial.is_some(), "the package is on trial");
    let config = EngineConfig {
        ui_sets: vec![nsh_base::registry(), registry],
        ..EngineConfig::new(selected.bundle)
    };
    let (settled, first_turn) = std::sync::mpsc::channel();
    let app = crate::Headless::start_controlled(config).unwrap();
    app.engine()
        .control()
        .flush(move |_| settled.send(()).unwrap());
    first_turn
        .recv_timeout(crate::isolated::scaled_duration(Duration::from_secs(30)))
        .expect("the engine answers");
    drop(app);
}

#[test]
fn a_ui_that_never_shows_the_main_screen_is_not_installed() {
    let Some(_home) = isolated!() else { return };
    for ui in [
        "0;",
        "await new Promise(() => {});",
        // Drawn by the host in place of a UI that lacks required screens.
        r#"import { component } from "nsh:rt";
           import { mount, nativeModule } from "nsh";
           const { MixedRoot } = nativeModule("patina/desktop");
           mount(() => component(MixedRoot, {}));"#,
    ] {
        let channel = Channel::updated_to(2);
        run_and_quit(&channel, ui, iptv_app::mixed::screens_registry());
        assert!(!iptv_app::mixed::root_mounted());
        channel.assert_settled_on(2);
    }
}

#[test]
fn a_ui_that_shows_the_main_screen_is_installed_when_the_viewer_quits() {
    let Some(_home) = isolated!() else { return };
    let channel = Channel::updated_to(2);
    // This registry's root takes a UI without the packaged screens.
    let ui = r#"import { component } from "nsh:rt";
        import { mount, nativeModule } from "nsh";
        const { MixedRoot } = nativeModule("patina/desktop");
        mount(() => component(MixedRoot, {}));"#;
    run_and_quit(&channel, ui, iptv_app::mixed::registry());
    assert!(iptv_app::mixed::root_mounted());
    channel.assert_settled_on(3);
}

// ---- A download over HTTP, in a process of its own ----

const DOWNLOAD: &str = "PATINA_TEST_UI_DOWNLOAD";

/// Serves a feed. The first transfer of the package stops halfway and stays
/// open. Later ones honor the range they ask for.
struct Feed {
    url: String,
    public: String,
    files: Arc<Mutex<FeedFiles>>,
    ranges: Arc<Mutex<Vec<usize>>>,
}

impl Feed {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let files: Arc<Mutex<FeedFiles>> = Arc::default();
        let ranges: Arc<Mutex<Vec<usize>>> = Arc::default();
        let feed = Self {
            url: format!("http://{}/latest.json", listener.local_addr().unwrap()),
            public: String::new(),
            files: files.clone(),
            ranges: ranges.clone(),
        };
        std::thread::spawn(move || {
            let mut held = None;
            for stream in listener.incoming() {
                serve(stream.unwrap(), &files, &ranges, &mut held);
            }
        });
        feed
    }

    fn offer(&mut self, build: u64, package: Vec<u8>) {
        use base64::Engine as _;
        use ring::signature::KeyPair as _;
        let b64 = base64::engine::general_purpose::STANDARD;
        let key = ring::signature::Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        self.public = b64.encode(key.public_key());
        let hash = ring::digest::digest(&ring::digest::SHA256, &package);
        let sha256: String = hash.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        let manifest = serde_json::json!({
            "id": ID, "version": format!("1.0.{build}"), "platforms": {},
            "package": {
                "version": format!("1.0.{build}"), "build": build, "url": "ui.nshpkg",
                "sha256": sha256, "size": package.len(), "minRuntime": "0.0.1",
            },
        })
        .to_string()
        .into_bytes();
        let signed = key.sign(&[b"nsh-updater-manifest\0", manifest.as_slice()].concat());
        *self.files.lock().unwrap() = vec![
            ("/latest.json".into(), manifest),
            ("/latest.json.sig".into(), b64.encode(signed).into_bytes()),
            ("/ui.nshpkg".into(), package),
        ];
    }
}

fn serve(
    stream: TcpStream,
    files: &Mutex<FeedFiles>,
    ranges: &Mutex<Vec<usize>>,
    held: &mut Option<TcpStream>,
) {
    let mut lines = BufReader::new(&stream).lines().map_while(Result::ok);
    let request = lines.next().unwrap_or_default();
    let mut from = 0;
    for line in lines.take_while(|line| !line.is_empty()) {
        if let Some(range) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
            from = range.trim_end_matches('-').parse().unwrap();
        }
    }
    let path = request.split(' ').nth(1).unwrap_or_default();
    let files = files.lock().unwrap();
    let Some((_, body)) = files.iter().find(|(name, _)| name == path) else {
        return;
    };
    let status = if from > 0 {
        "206 Partial Content"
    } else {
        "200 OK"
    };
    let total = body.len();
    let mut out = &stream;
    // The client may be gone: what it got is what the test checks.
    let _ = write!(
        out,
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nContent-Range: bytes {from}-{}/{total}\r\nConnection: close\r\n\r\n",
        total - from,
        total - 1
    );
    let package = path.ends_with(".nshpkg");
    let hold = package && ranges.lock().unwrap().is_empty();
    let end = if hold { total / 2 } else { total };
    let _ = out.write_all(&body[from..end]);
    if package {
        ranges.lock().unwrap().push(from);
    }
    if hold {
        *held = Some(stream);
    }
}

/// The process that downloads: the installed UI, on its own engine.
fn download_in(support: &Path) {
    let config = fs::read(support.join("config.json")).unwrap();
    let selected = select(
        Bundle::source("0;".into()).with_app_id(Some(ID)),
        &config,
        support,
        || true,
    );
    let (sink, _batches) = batch_sink();
    let _engine = Engine::start(
        EngineConfig {
            network: Some(nsh_engine::net::network()),
            support_dir: Some(support.to_owned()),
            ..EngineConfig::new(selected.bundle)
        },
        || nsh_core::ApproxTextEngine,
        sink,
    )
    .unwrap();
    let next = updates_dir(support, ID).join(NEXT);
    iptv_net::testing::eventually("the package is downloaded", Duration::from_secs(60), || {
        next.exists()
    });
}

struct Sink(std::sync::mpsc::Sender<()>);

impl nsh_engine::MountSink for Sink {
    fn submit(&self, _: nsh_core::MountBatch) {
        let _ = self.0.send(());
    }
}

fn batch_sink() -> (Sink, std::sync::mpsc::Receiver<()>) {
    let (tx, rx) = std::sync::mpsc::channel();
    (Sink(tx), rx)
}

/// Ends the download's process with the test, however the test ends.
struct Process(std::process::Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn an_interrupted_download_never_runs_and_resumes() {
    if let Some(support) = std::env::var_os(DOWNLOAD) {
        return download_in(Path::new(&support));
    }
    let mut feed = Feed::start();
    let mut channel = Channel::new();
    // The installed UI checks for an update and downloads it.
    let mut contents = channel.contents(2);
    contents.source = r#"import { checkForPackage, downloadPackage } from "nsh/updater";
        if (await checkForPackage()) await downloadPackage();"#
        .into();
    channel.put(NEXT, &channel.sign(&contents));
    channel.launch().trial.unwrap().healthy();

    let mut contents = channel.contents(3);
    contents.assets.push(("large".into(), vec![3; 300_000]));
    let package = channel.sign(&contents);
    let half = package.len() / 2;
    feed.offer(3, package);
    channel.feed = (feed.url.clone(), feed.public.clone());
    fs::write(channel.support.path().join("config.json"), channel.config()).unwrap();

    let download = || {
        let name = std::thread::current().name().unwrap().to_owned();
        let child = Command::new(std::env::current_exe().unwrap())
            .args([&name, "--exact", "--nocapture", "--test-threads=1"])
            .env(DOWNLOAD, channel.support.path())
            .env("HOME", channel.support.path())
            .spawn()
            .unwrap();
        Process(child)
    };
    let partial = || {
        fs::read_dir(&channel.dir)
            .unwrap()
            .flatten()
            .find(|entry| entry.path().extension().is_some_and(|ext| ext == "part"))
            .map(|entry| entry.metadata().unwrap().len() as usize)
    };

    let interrupted = download();
    iptv_net::testing::eventually("half the package arrived", Duration::from_secs(60), || {
        partial() == Some(half)
    });
    drop(interrupted); // Killed.
    channel.assert_settled_on(2);
    assert_eq!(partial(), Some(half), "a launch keeps what arrived");

    let status = download().0.wait().unwrap();
    assert!(status.success(), "the second process finished the download");
    assert_eq!(*feed.ranges.lock().unwrap(), [0, half], "it resumed");
    let launch = channel.launch();
    assert_eq!(launch.build, Some(3));
    launch.trial.unwrap().healthy();
    channel.assert_settled_on(3);
}
