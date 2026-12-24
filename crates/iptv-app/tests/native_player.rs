//! Real Linux GTK/GL surfaces playing generated streams, and real key and
//! button events in the app's window. The lifecycle and input lanes run under
//! Xvfb. The cadence test uses a visible Wayland output.
#![cfg(all(target_os = "linux", debug_assertions))]
use gtk::{glib, prelude::*};
use nsh_core::prelude::*;
use nsh_platform_linux::{AppOptions, AppView, Root, gtk4 as gtk};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    os::unix::net::UnixListener,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

static URL: OnceLock<String> = OnceLock::new();
static STEP: AtomicUsize = AtomicUsize::new(0);
static MAIN_COMPACT: AtomicBool = AtomicBool::new(false);
static READY: AtomicUsize = AtomicUsize::new(0);
static POSITIONS: AtomicUsize = AtomicUsize::new(0);
static IDLE: AtomicBool = AtomicBool::new(false);
static FRAMES: AtomicUsize = AtomicUsize::new(0);
static DIAGNOSTICS: AtomicBool = AtomicBool::new(false);
static TIMING_REPORTS: Mutex<Vec<Value>> = Mutex::new(Vec::new());
static PLAYBACK_SAMPLE: Mutex<Option<Value>> = Mutex::new(None);
static X11_PIP_HINTS: Mutex<Vec<bool>> = Mutex::new(Vec::new());

fn policy(public_only: bool) -> iptv_net::playback::PlaybackPolicy {
    iptv_net::playback::PlaybackPolicy {
        public_only,
        allow_private_fixture: true,
        ..Default::default()
    }
}
fn components(components: &nsh_platform_linux::Components) {
    iptv_player_mpv::register(components, policy);
}
#[component]
fn PlayerProbe() -> impl IntoElement {
    let step = signal(0usize);
    let diagnostics = signal(false);
    let main_compact = Cell::new(false);
    let _timer = set_interval(Duration::from_millis(10), move || {
        step.set(STEP.load(Ordering::SeqCst));
        diagnostics.set(DIAGNOSTICS.load(Ordering::SeqCst));
        let compact = MAIN_COMPACT.load(Ordering::SeqCst);
        if main_compact.replace(compact) != compact {
            iptv_player_mpv::compact_main_window(compact.then_some((320.0, 180.0)));
        }
    });
    native(iptv_player_mpv::PLAYER_VIEW)
        .flex_1()
        .prop("popupSurface", || json!(7))
        .prop("source", move || {
            if step.get() >= 6 {
                Value::Null
            } else {
                json!({"url": URL.get().unwrap(), "token":1, "live":false,
                "headers":{}, "publicOnly":false, "reconnect":false})
            }
        })
        .prop(iptv_player_mpv::PLAYBACK_DIAGNOSTICS_PROP, move || {
            json!(diagnostics.get())
        })
        .prop("muted", || json!(true))
        .prop("pip", move || json!({"window":matches!(step.get(),1|2)}))
        .on_native_event(|event: &NativeEvent| {
            if event.name.as_ref() == "state" && event.data["state"] == "ready" {
                READY.fetch_add(1, Ordering::SeqCst);
            }
            if event.name.as_ref() == "size"
                && event.data["width"] == 160
                && event.data["height"] == 90
            {
                FRAMES.fetch_add(1, Ordering::SeqCst);
            }
            if event.name.as_ref() == "position"
                && event.data["ms"].as_u64().is_some_and(|ms| ms > 0)
            {
                POSITIONS.fetch_add(1, Ordering::SeqCst);
            }
            if event.name.as_ref() == "state" && event.data["state"] == "idle" {
                IDLE.store(true, Ordering::SeqCst);
            }
            assert_ne!(
                event.name.as_ref(),
                "error",
                "native generated playback reported an error"
            );
        })
}
#[component]
fn PipProbe() -> impl IntoElement {
    let step = signal(0usize);
    let _timer = set_interval(Duration::from_millis(10), move || {
        step.set(STEP.load(Ordering::SeqCst))
    });
    native(iptv_player_mpv::PIP_VIEW)
        .flex_1()
        .prop("surface", move || {
            if step.get() >= 4 {
                json!(7)
            } else {
                Value::Null
            }
        })
        .prop("compact", move || json!(step.get() == 4))
}
fn wait(reason: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    let context = glib::MainContext::default();
    while !ready() {
        assert!(
            Instant::now() < deadline,
            "missing native acknowledgement: {reason}"
        );
        while context.pending() {
            context.iteration(false);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn areas(widget: &gtk::Widget) -> Vec<gtk::GLArea> {
    let mut found = Vec::new();
    if let Ok(area) = widget.clone().downcast::<gtk::GLArea>() {
        found.push(area);
    }
    let mut child = widget.first_child();
    while let Some(widget) = child {
        found.extend(areas(&widget));
        child = widget.next_sibling();
    }
    found
}
fn all_areas(root: &gtk::Widget) -> Vec<gtk::GLArea> {
    let mut found = areas(root);
    for toplevel in gtk::Window::list_toplevels() {
        let Ok(widget) = toplevel.downcast::<gtk::Widget>() else {
            continue;
        };
        for area in areas(&widget) {
            if !found.contains(&area) {
                found.push(area);
            }
        }
    }
    found
}
fn assert_video_framebuffer(area: &gtk::GLArea) {
    let window = area.root().and_downcast::<gtk::Window>().unwrap();
    let surface = window.surface().expect("mapped player window");
    let bounds = area.compute_bounds(&window).expect("video in window");
    let backing_scale = area.scale_factor();
    let scale = surface.scale();
    for (allocation, extent) in [
        (area.width(), bounds.width()),
        (area.height(), bounds.height()),
    ] {
        let backing = f64::from(allocation * backing_scale);
        let output = f64::from(extent) * scale;
        // The child allocation is in integer logical pixels. Allow that
        // rounding plus subpixel error in GSK's single-precision transform.
        assert!(
            backing >= output - 0.01 && backing < output + f64::from(backing_scale) + 0.01,
            "GL framebuffer spans {backing} pixels for {output:.2} physical output pixels"
        );
    }
}
struct Server {
    address: SocketAddr,
    requests: Arc<AtomicUsize>,
    stopped: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Server {
    fn new(body: Vec<u8>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let requests = Arc::new(AtomicUsize::new(0));
        let count = requests.clone();
        let stopped = Arc::new(AtomicBool::new(false));
        let stop = stopped.clone();
        let thread = std::thread::spawn(move || {
            'connections: while let Ok((mut stream, _)) = listener.accept() {
                if stop.load(Ordering::SeqCst) {
                    return;
                }
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                stream
                    .set_write_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut request = Vec::new();
                while !request.windows(4).any(|part| part == b"\r\n\r\n") {
                    let mut byte = [0];
                    if stream.read_exact(&mut byte).is_err() {
                        continue 'connections;
                    }
                    request.push(byte[0]);
                    assert!(request.len() < 8192);
                }
                count.fetch_add(1, Ordering::SeqCst);
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream
                    .write_all(header.as_bytes())
                    .and_then(|_| stream.write_all(&body));
            }
        });
        Self {
            address,
            requests,
            stopped,
            thread: Some(thread),
        }
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.address);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Assertion unwinding closes native engines and GL contexts while GTK's
/// private display and the generated HTTP fixture still exist.
#[derive(Default)]
struct Cleanup(Vec<(gtk::Window, std::rc::Rc<AppView>)>);
impl Drop for Cleanup {
    fn drop(&mut self) {
        for (window, view) in self.0.iter().rev() {
            view.stop();
            window.destroy();
        }
        let context = glib::MainContext::default();
        for _ in 0..100 {
            if !context.pending() {
                break;
            }
            context.iteration(false);
        }
    }
}
fn window(root: Root, directory: &std::path::Path) -> (gtk::Window, std::rc::Rc<AppView>) {
    let view = AppView::new(AppOptions {
        title: "Generated native player".into(),
        data_dir: Some(directory.to_path_buf()),
        app_id: "com.hantekllc.patina.generated-native-test".into(),
        ..Default::default()
    });
    let window = gtk::Window::builder()
        .title("Generated native player")
        .default_width(320)
        .default_height(180)
        .build();
    window.set_child(Some(&view.widget()));
    view.load(nsh_engine::App::Rust(root));
    window.present();
    (window, view)
}

const HYPRLAND_FIXTURE: &str = "generated-compositor";

fn compositor_socket() -> UnixListener {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").expect("private native runtime directory");
    let directory = std::path::PathBuf::from(runtime)
        .join("hypr")
        .join(HYPRLAND_FIXTURE);
    std::fs::create_dir_all(&directory).unwrap();
    let listener = UnixListener::bind(directory.join(".socket.sock")).unwrap();
    listener.set_nonblocking(true).unwrap();
    listener
}

fn expect_compositor_request(
    listener: &UnixListener,
    transition: &str,
    expected: &[u8],
    reply: &[u8],
) {
    let mut connection = None;
    wait(transition, || match listener.accept() {
        Ok((stream, _)) => {
            connection = Some(stream);
            true
        }
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => false,
        Err(error) => panic!("accept generated compositor request: {error}"),
    });
    let mut stream = connection.unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut request = vec![0; expected.len()];
    stream.read_exact(&mut request).unwrap();
    assert_eq!(request, expected);
    stream.write_all(reply).unwrap();
}

fn expect_compositor_snapshot(listener: &UnixListener, transition: &str, clients: &[u8]) {
    expect_compositor_request(listener, transition, b"j/clients", clients);
    expect_compositor_request(listener, transition, b"j/monitors", b"[]");
}

#[test]
#[ignore = "requires an isolated Xvfb display and software GL; shared CI plan runs it explicitly"]
fn native_gtk_player_shares_pip_frames_and_recreates_only_after_context_loss() {
    if !isolated_native("native_gtk_player_shares_pip_frames_and_recreates_only_after_context_loss")
    {
        return;
    }
    let (directory, server) = generated_environment(Clip::Lifecycle);
    let mut cleanup = Cleanup::default();
    let (main, view) = window(Root::of::<PlayerProbe>(), directory.path());
    cleanup.0.push((main.clone(), view.clone()));
    wait("mounted primary GTK area", || {
        !areas(&view.widget()).is_empty()
    });
    wait("decoded frame and native play event", || {
        READY.load(Ordering::SeqCst) > 0
            && POSITIONS.load(Ordering::SeqCst) >= 2
            && FRAMES.load(Ordering::SeqCst) > 0
    });
    let primary = areas(&view.widget()).pop().expect("persistent player area");
    assert!(primary.is_realized());
    assert_video_framebuffer(&primary);
    let context = primary.context().expect("native GL context");
    assert!(TIMING_REPORTS.lock().unwrap().is_empty());
    DIAGNOSTICS.store(true, Ordering::SeqCst);
    let has_request_timing = |report: &Value| report["max_request_to_draw_us"].is_u64();
    wait("main surface timing and correlated mpv sample", || {
        TIMING_REPORTS
            .lock()
            .unwrap()
            .iter()
            .any(has_request_timing)
            && PLAYBACK_SAMPLE.lock().unwrap().is_some()
    });
    {
        let reports = TIMING_REPORTS.lock().unwrap();
        let report = reports
            .iter()
            .find(|report| has_request_timing(report))
            .unwrap();
        let playback = PLAYBACK_SAMPLE.lock().unwrap();
        let sample = playback.as_ref().unwrap();
        assert!(report["player"].is_u64());
        assert!(report["entry"].is_i64());
        assert_eq!(report["player"], sample["player"]);
        assert_eq!(report["entry"], sample["entry"]);
        assert_eq!(report["popup"], false);
        assert!(report["fresh_draws"].as_u64().unwrap() > 0);
        assert!(report["max_draw_us"].is_u64());
        assert!(report["framebuffer_px"][0].as_u64().unwrap() > 0);
        assert_eq!(report["render_gpu"], "software");
        if report["presentations_reported"] == 0 {
            assert!(report["max_draw_to_present_us"].is_null());
        }
    }
    let original_requests = server.requests.load(Ordering::SeqCst);
    assert!(original_requests > 0);

    // The real main window calls this callback on NSH's engine thread.
    // Observe the IPC worker behind it before the separate popup is mounted.
    let compositor = compositor_socket();
    MAIN_COMPACT.store(true, Ordering::SeqCst);
    expect_compositor_snapshot(
        &compositor,
        "main-window PiP entry reaches the compositor",
        b"[]",
    );
    wait("main-window PiP sets X11 hints", || {
        *X11_PIP_HINTS.lock().unwrap() == [true]
    });
    MAIN_COMPACT.store(false, Ordering::SeqCst);
    expect_compositor_snapshot(
        &compositor,
        "main-window PiP exit reaches the compositor",
        b"[]",
    );
    wait("main-window PiP clears X11 hints", || {
        *X11_PIP_HINTS.lock().unwrap() == [true, false]
    });

    let (send, received) = std::sync::mpsc::channel();
    let restored_title = "Synthetic restored window\u{2063}";
    assert!(iptv_player_mpv::restore_hyprland_compact_window(
        restored_title.to_owned(),
        move |restored| {
            let _ = send.send(restored);
        },
    ));
    let snapshot = |title, pinned| {
        let pid = std::process::id();
        serde_json::to_vec(&json!([
            {"title": title, "pinned": pinned, "pid": pid, "address": "0x101"},
            {"title": "Synthetic restored window", "pinned": false, "pid": pid, "address": "0x102"},
        ]))
        .unwrap()
    };
    let compact = snapshot(iptv_player_mpv::pip_window::TITLE, true);
    let restored = snapshot(restored_title, false);
    expect_compositor_snapshot(
        &compositor,
        "the deferred restore reaches the compositor",
        &compact,
    );
    expect_compositor_request(
        &compositor,
        "the compact window is still pinned",
        b"j/clients",
        &compact,
    );
    assert!(received.try_recv().is_err());
    expect_compositor_snapshot(&compositor, "the deferred restore retries", &restored);
    expect_compositor_request(
        &compositor,
        "verify the restored window",
        b"j/clients",
        &restored,
    );
    let mut acknowledged = None;
    wait("Hyprland restore completes", || {
        acknowledged = received.try_recv().ok();
        acknowledged.is_some()
    });
    assert_eq!(acknowledged, Some(true));
    drop(compositor);
    assert_eq!(primary.context().unwrap(), context);

    let (popup, pip) = window(Root::of::<PipProbe>(), directory.path());
    cleanup.0.push((popup.clone(), pip.clone()));
    STEP.store(1, Ordering::SeqCst);
    wait("PiP shared GL area", || {
        areas(&pip.widget())
            .iter()
            .any(|a| a.is_realized() && a.context().is_some())
    });
    let shared = areas(&pip.widget()).pop().unwrap();
    assert_video_framebuffer(&shared);
    assert_eq!(shared.context().unwrap(), context);
    assert_eq!(areas(&view.widget())[0], primary);
    assert_eq!(
        server.requests.load(Ordering::SeqCst),
        original_requests,
        "PiP must not open another stream"
    );
    STEP.store(3, Ordering::SeqCst);
    wait("PiP area retired", || areas(&pip.widget()).is_empty());
    assert!(primary.is_realized());
    STEP.store(4, Ordering::SeqCst);
    wait("explicit popup surface GL area", || {
        areas(&pip.widget()).iter().any(|a| a.is_realized())
    });
    let explicit = areas(&pip.widget()).pop().unwrap();
    assert_eq!(explicit.context().unwrap(), context);
    assert_eq!(server.requests.load(Ordering::SeqCst), original_requests);
    STEP.store(5, Ordering::SeqCst);
    pip.stop();
    popup.destroy();
    wait("popup teardown", || !explicit.is_realized());
    assert!(
        primary.is_realized(),
        "closing PiP must keep the main video surface realized"
    );
    let ready = READY.load(Ordering::SeqCst);
    let positions = POSITIONS.load(Ordering::SeqCst);
    main.set_child(None::<&gtk::Widget>);
    wait("native context loss", || !primary.is_realized());
    main.set_child(Some(&view.widget()));
    wait("context recreation and resumed decoding", || {
        primary.is_realized()
            && READY.load(Ordering::SeqCst) > ready
            && POSITIONS.load(Ordering::SeqCst) > positions
            && server.requests.load(Ordering::SeqCst) > original_requests
    });
    assert_eq!(areas(&view.widget())[0], primary);
    IDLE.store(false, Ordering::SeqCst);
    STEP.store(6, Ordering::SeqCst);
    wait("explicit source stop", || IDLE.load(Ordering::SeqCst));
    view.stop();
    main.destroy();
    wait("main surface teardown", || !primary.is_realized());
}

/// Run on a visible 60 Hz Wayland output. The Xvfb lifecycle test exercises the
/// ordinary composited fallback but has no hardware presentation feedback.
#[test]
#[cfg(feature = "test-support")]
#[ignore = "requires a visible 60 Hz Wayland display"]
fn native_wayland_video_keeps_up_with_60hz_presentation() {
    if !isolated_native("native_wayland_video_keeps_up_with_60hz_presentation") {
        return;
    }
    run_selection(Clip::Cadence);
}

#[cfg(feature = "test-support")]
fn measure_presentations(window: &gtk::Window, area: &gtk::GLArea) {
    let bounds = area
        .compute_bounds(window)
        .expect("video inside the window");
    assert!(
        bounds.width() >= (window.width() - 1) as f32
            && bounds.height() >= (window.height() - 1) as f32,
        "the selected channel must fill the window (video {bounds:?}, window {}x{})",
        window.width(),
        window.height()
    );
    let surface = window.surface().expect("mapped Wayland window");
    let display = surface.display();
    assert_eq!(display.type_().name(), "GdkWaylandDisplay");
    let monitor = display
        .monitor_at_surface(&surface)
        .expect("visible output");
    let refresh = monitor.refresh_rate();
    assert!(
        (59_000..=61_000).contains(&refresh),
        "requires a 60 Hz output, got {refresh} mHz"
    );
    let clock = area.frame_clock().unwrap();
    let fresh = iptv_player_mpv::observe_fresh_video_frames();
    let last = std::cell::Cell::new(fresh.get());
    let frames = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let collected = frames.clone();
    let handler = clock.connect_after_paint(move |clock| {
        let count = fresh.get();
        if last.replace(count) != count
            && let Some(timing) = clock.current_timings()
        {
            collected.borrow_mut().push(timing);
        }
    });
    const SAMPLE_SECONDS: i64 = 15;
    let start = glib::monotonic_time() + 2_000_000;
    let end = start + SAMPLE_SECONDS * 1_000_000;
    // Observe both sides of the sample: the decoder warms up before it starts
    // and the compositor can acknowledge the last paint after it ends.
    wait("Wayland presentation sample", || {
        glib::monotonic_time() >= end + 100_000
    });
    clock.disconnect(handler);
    let samples = frames.borrow();
    let paints = samples
        .iter()
        .filter(|t| (start..end).contains(&t.frame_time()))
        .count();
    let mut presentations: Vec<_> = samples
        .iter()
        .map(|timing| timing.presentation_time())
        .filter(|time| (start..end).contains(time))
        .collect();
    presentations.sort_unstable();
    presentations.dedup();
    let fps = presentations.len() as f64 / SAMPLE_SECONDS as f64;
    let refresh_us = 1_000_000_000.0 / f64::from(refresh);
    let long_gaps = presentations
        .windows(2)
        .filter(|pair| (pair[1] - pair[0]) as f64 > 1.5 * refresh_us)
        .count();
    eprintln!(
        "generated video: {} presentations in {SAMPLE_SECONDS}s ({fps:.2} fps), {paints} fresh mpv paints, \
         {long_gaps} intervals longer than 1.5 refreshes, output scale {}",
        presentations.len(),
        surface.scale()
    );
    assert!(
        fps >= 59.0,
        "60 fps generated video presented at {fps:.1} fps"
    );
    assert_video_framebuffer(area);
}

#[derive(Clone, Copy)]
enum Clip {
    Lifecycle,
    #[cfg(feature = "test-support")]
    Cadence,
}
fn generated_environment(clip: Clip) -> (tempfile::TempDir, Server) {
    let (size, fps, seconds, codec) = match clip {
        Clip::Lifecycle => ((160, 90), 10, 120, "mpeg2video"),
        #[cfg(feature = "test-support")]
        Clip::Cadence => ((1280, 720), 60, 30, "libx264"),
    };
    let _ = env_logger::Builder::new()
        .filter_level(log::LevelFilter::Info)
        .is_test(true)
        .format(|buffer, record| {
            match record.target() {
                "iptv_player_mpv::frame_timing" => {
                    TIMING_REPORTS
                        .lock()
                        .unwrap()
                        .push(serde_json::from_str(&record.args().to_string()).unwrap());
                }
                "iptv_player_mpv::playback_stats" => {
                    *PLAYBACK_SAMPLE.lock().unwrap() =
                        Some(serde_json::from_str(&record.args().to_string()).unwrap());
                }
                "iptv_player_mpv::mpv::x11" => {
                    if let Some(above) = record
                        .args()
                        .to_string()
                        .strip_prefix("iptv window: X11 picture-in-picture hints enabled: ")
                    {
                        X11_PIP_HINTS.lock().unwrap().push(above.parse().unwrap());
                    }
                }
                _ => {}
            }
            writeln!(
                buffer,
                "{} {}: {}",
                record.level(),
                record.target(),
                record.args()
            )
        })
        .try_init();
    gtk::init().expect("mandatory native GTK initialization");
    nsh_platform_linux::set_components(components);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("generated-native.ts");
    assert!(
        std::process::Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                &format!("testsrc2=s={}x{}:r={fps}", size.0, size.1),
                "-t",
                &seconds.to_string(),
                "-an",
                "-c:v",
                codec,
                "-f",
                "mpegts"
            ])
            .arg(&path)
            .status()
            .expect("ffmpeg")
            .success()
    );
    let server = Server::new(std::fs::read(path).unwrap());
    URL.set(format!("http://{}/generated.ts", server.address))
        .unwrap();
    (directory, server)
}

#[test]
#[cfg(feature = "test-support")]
#[ignore = "explicit sequential journey runner uses its own Xvfb display"]
fn native_selection_reaches_a_correlated_render_submission() {
    if !isolated_native("native_selection_reaches_a_correlated_render_submission") {
        return;
    }
    run_selection(Clip::Lifecycle);
}

#[cfg(feature = "test-support")]
fn run_selection(clip: Clip) {
    use iptv_providers::{
        SecretUrl,
        model::{M3uSourceConfig, Source, SourceConfig},
    };
    use iptv_store_sqlite::{DatabaseKey, SourcePolicy, Store};
    let home = tempfile::tempdir().unwrap();
    let shared_sample = match clip {
        Clip::Lifecycle => std::env::var_os("IPTV_PERF_SAMPLE"),
        Clip::Cadence => None,
    };
    let sample = shared_sample
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| home.path().join("selection.json"));
    if sample.exists() {
        std::fs::remove_file(&sample).unwrap();
    }
    // SAFETY: this exact native test runs in a fresh process; configure it before
    // GTK, the real application, or its workers can read the environment.
    unsafe {
        std::env::set_var("HOME", home.path());
        std::env::set_var("IPTV_PERF_NATIVE_SAMPLE", &sample);
        std::env::set_var("IPTV_RS_TEST_LOCALE", "en-US");
    }
    let ready = home.path().join("native-ready");
    // SAFETY: GTK and application workers have not started in this isolated child.
    unsafe {
        std::env::set_var("IPTV_PERF_NATIVE_READY", &ready);
    }
    iptv_app::install_test_key([0x54; 32]);
    let (directory, server) = generated_environment(clip);
    let data = home.path().join(".local/share/iptv-rs");
    std::fs::create_dir_all(&data).unwrap();
    let _recording_host = RecordingHost(data.clone());
    let playlist = format!(
        "#EXTM3U\n#EXTINF:-1 group-title=\"Synthetic\",Generated channel\nhttp://{}/generated.ts\n",
        server.address
    );
    let file = home.path().join("generated.m3u");
    std::fs::write(&file, &playlist).unwrap();
    let mut store = Store::open_encrypted(
        data.join("iptv.sqlite"),
        &DatabaseKey::from_bytes([0x54; 32]),
    )
    .unwrap();
    let source = store
        .add_source(&Source {
            name: "Generated native journey".into(),
            config: SourceConfig::M3u(M3uSourceConfig {
                location: SecretUrl::new(file.to_string_lossy()),
                user_agent: None,
                referrer: None,
                origin: None,
            }),
        })
        .unwrap();
    let parsed = iptv_providers::m3u::parse_m3u(&playlist);
    store
        .replace_catalog(source, &parsed.groups, &parsed.channels.items, &[], &[])
        .unwrap();
    store
        .set_source_policy(
            source,
            SourcePolicy {
                refresh_on_start: false,
                ..Default::default()
            },
        )
        .unwrap();
    drop(store);
    let mut settings = iptv_settings::Settings::new();
    settings
        .set("epg.update", iptv_settings::Value::choice("on_request"))
        .unwrap();
    if matches!(clip, Clip::Cadence) {
        // Enter in overlay mode opens the selected channel full-window.
        settings
            .set("guide.browse_mode", iptv_settings::Value::choice("overlay"))
            .unwrap();
    }
    std::fs::write(data.join("settings.json"), settings.to_json_string()).unwrap();
    let mut cleanup = Cleanup::default();
    let (main, view) = window(Root::of::<iptv_app::NativePlayerApp>(), directory.path());
    cleanup.0.push((main.clone(), view.clone()));
    main.set_default_size(1280, 720);
    wait("persistent native surface realized before Enter", || {
        all_areas(&view.widget())
            .iter()
            .any(|area| area.is_realized() && area.context().is_some())
    });
    if let Some(player_window) = all_areas(&view.widget())
        .into_iter()
        .find_map(|area| area.root().and_downcast::<gtk::Window>())
    {
        player_window.set_default_size(1280, 720);
    }
    std::fs::write(&ready, "ready").unwrap();
    wait(
        "actual App Enter selection reaches its current-source render",
        || sample.exists(),
    );
    assert!(shown("settings-layer").is_none());
    let evidence: Value = serde_json::from_slice(&std::fs::read(sample).unwrap()).unwrap();
    let events = evidence["events"].as_array().unwrap();
    assert_eq!(events.len(), 2, "one start and one renderer terminal");
    assert_eq!(
        events[0]["token"], events[1]["token"],
        "originating selection token"
    );
    assert_eq!(events[1]["kind"], "first-render");
    assert_eq!(
        evidence["counters"]["player_opens"], 1,
        "one actual App player open"
    );
    if matches!(clip, Clip::Cadence) {
        let area = all_areas(&view.widget())
            .into_iter()
            .find(|area| area.is_realized() && area.context().is_some())
            .expect("active player area");
        let player_window = area
            .root()
            .and_downcast::<gtk::Window>()
            .unwrap_or_else(|| main.clone());
        measure_presentations(&player_window, &area);
    }
    drop(cleanup);
}

/// Key and button events the X server itself sends (XTest), so they take GTK's
/// and NSH's whole input path. The headless driver skips that path: its
/// `back()` kept working when the desktop window's own Back keys did not (#691).
#[cfg(feature = "test-support")]
struct XInput {
    display: *mut libc::c_void,
    keycode: unsafe extern "C" fn(*mut libc::c_void, libc::c_ulong) -> u8,
    set_focus:
        unsafe extern "C" fn(*mut libc::c_void, libc::c_ulong, libc::c_int, libc::c_ulong) -> i32,
    sync: unsafe extern "C" fn(*mut libc::c_void, libc::c_int) -> i32,
    key: unsafe extern "C" fn(*mut libc::c_void, libc::c_uint, libc::c_int, libc::c_ulong) -> i32,
    button:
        unsafe extern "C" fn(*mut libc::c_void, libc::c_uint, libc::c_int, libc::c_ulong) -> i32,
    motion: unsafe extern "C" fn(
        *mut libc::c_void,
        libc::c_int,
        libc::c_int,
        libc::c_int,
        libc::c_ulong,
    ) -> i32,
    window_xid: unsafe extern "C" fn(*mut libc::c_void) -> libc::c_ulong,
}
#[cfg(feature = "test-support")]
impl XInput {
    const RETURN: libc::c_ulong = 0xff0d;
    const ESCAPE: libc::c_ulong = 0xff1b;
    const LEFT: libc::c_ulong = 0xff51;
    const ALT_L: libc::c_ulong = 0xffe9;
    const BACK_BUTTON: libc::c_uint = 8;

    fn open() -> Self {
        /// The function `name` of `library` (null: one already loaded).
        unsafe fn function<T: Copy>(library: *mut libc::c_void, name: &std::ffi::CStr) -> T {
            // SAFETY: the caller names a C function of type `T`.
            unsafe {
                let found = libc::dlsym(library, name.as_ptr());
                assert!(!found.is_null(), "missing {name:?}");
                std::mem::transmute_copy(&found)
            }
        }
        let library = |name: &std::ffi::CStr| {
            // SAFETY: loads a system library, which stays loaded.
            let library = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_NOW) };
            assert!(!library.is_null(), "missing {name:?}");
            library
        };
        let (x11, xtst) = (library(c"libX11.so.6"), library(c"libXtst.so.6"));
        // SAFETY: the signatures are Xlib's, XTest's and GDK's; the connection
        // is this test's own.
        unsafe {
            let open: unsafe extern "C" fn(*const libc::c_char) -> *mut libc::c_void =
                function(x11, c"XOpenDisplay");
            let display = open(std::ptr::null());
            assert!(!display.is_null(), "requires an X11 display");
            Self {
                display,
                keycode: function(x11, c"XKeysymToKeycode"),
                set_focus: function(x11, c"XSetInputFocus"),
                sync: function(x11, c"XSync"),
                key: function(xtst, c"XTestFakeKeyEvent"),
                button: function(xtst, c"XTestFakeButtonEvent"),
                motion: function(xtst, c"XTestFakeMotionEvent"),
                window_xid: function(std::ptr::null_mut(), c"gdk_x11_surface_get_xid"),
            }
        }
    }

    /// The keyboard goes to `window`, as a window manager would give it (Xvfb
    /// has none).
    fn focus(&self, window: &gtk::Window) {
        use glib::translate::ToGlibPtr;
        let surface = window.surface().expect("mapped window");
        assert_eq!(surface.display().type_().name(), "GdkX11Display");
        let pointer: *mut gtk::gdk::ffi::GdkSurface = surface.to_glib_none().0;
        // SAFETY: an X11 surface's window, on this test's connection.
        unsafe {
            (self.set_focus)(self.display, (self.window_xid)(pointer.cast()), 2, 0);
            (self.sync)(self.display, 0);
        }
        wait("the app's window has the keyboard", || window.is_active());
    }

    /// Presses `keys` in order and releases them in reverse.
    fn press(&self, keys: &[libc::c_ulong]) {
        // SAFETY: XTest on this test's connection.
        unsafe {
            let codes: Vec<_> = keys
                .iter()
                .map(|&key| libc::c_uint::from((self.keycode)(self.display, key)))
                .collect();
            assert!(codes.iter().all(|&code| code != 0), "keys of the layout");
            for &code in &codes {
                (self.key)(self.display, code, 1, 0);
            }
            for &code in codes.iter().rev() {
                (self.key)(self.display, code, 0, 0);
            }
            (self.sync)(self.display, 0);
        }
    }

    /// Moves the pointer over the middle of `window`, which is at the screen's
    /// corner without a window manager.
    fn point(&self, window: &gtk::Window) {
        let pointer = gtk::EventControllerMotion::new();
        window.add_controller(pointer.clone());
        // SAFETY: XTest on this test's connection.
        unsafe {
            (self.motion)(self.display, -1, window.width() / 2, window.height() / 2, 0);
            (self.sync)(self.display, 0);
        }
        wait("the pointer is over the app's window", || {
            pointer.contains_pointer()
        });
        window.remove_controller(&pointer);
    }

    /// Presses and releases `button` where the pointer is.
    fn click(&self, button: libc::c_uint) {
        // SAFETY: XTest on this test's connection.
        unsafe {
            (self.button)(self.display, button, 1, 0);
            (self.button)(self.display, button, 0, 0);
            (self.sync)(self.display, 0);
        }
    }
}

/// The mapped view with test id `id` (NSH names its widget so).
#[cfg(feature = "test-support")]
fn shown(id: &str) -> Option<gtk::Widget> {
    fn find(widget: gtk::Widget, id: &str) -> Option<gtk::Widget> {
        if !widget.is_mapped() {
            return None;
        }
        if widget.widget_name() == id {
            return Some(widget);
        }
        let mut child = widget.first_child();
        while let Some(at) = child {
            child = at.next_sibling();
            if let Some(found) = find(at, id) {
                return Some(found);
            }
        }
        None
    }
    gtk::Window::list_toplevels()
        .into_iter()
        .find_map(|window| find(window, id))
}

#[cfg(feature = "test-support")]
#[test]
#[ignore = "requires an isolated Xvfb display and software GL; shared CI plan runs it explicitly"]
fn native_back_keys_and_button_go_back_in_the_main_window() {
    if !isolated_native("native_back_keys_and_button_go_back_in_the_main_window") {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    // SAFETY: this exact native test runs in a fresh process; configure it before
    // GTK, the real application, or its workers can read the environment.
    unsafe {
        std::env::set_var("HOME", home.path());
        std::env::set_var("IPTV_RS_TEST_LOCALE", "en-US");
    }
    iptv_app::install_test_key([0x54; 32]);
    gtk::init().expect("mandatory native GTK initialization");
    nsh_platform_linux::set_components(components);
    let _recording_host = RecordingHost(home.path().join(".local/share/iptv-rs"));
    let mut cleanup = Cleanup::default();
    let (host, view) = window(Root::of::<iptv_app::NativePlayerApp>(), home.path());
    cleanup.0.push((host, view));

    const WELCOME: &str = "wizard-welcome";
    const FORM: &str = "wizard-source-type";
    // The splash stays over the mounted screen for a while and takes its clicks.
    wait("the first run's welcome screen", || {
        shown(WELCOME).is_some() && shown("startup-splash").is_none()
    });
    assert!(shown("settings-layer").is_none());
    let main = shown(WELCOME)
        .and_then(|welcome| welcome.root())
        .and_downcast::<gtk::Window>()
        .expect("the app's main window");
    let input = XInput::open();
    input.focus(&main);
    input.point(&main);
    let backs: [(&str, &dyn Fn()); 3] = [
        ("Escape", &|| input.press(&[XInput::ESCAPE])),
        ("Alt+Left", &|| input.press(&[XInput::ALT_L, XInput::LEFT])),
        ("the mouse's back button", &|| {
            input.click(XInput::BACK_BUTTON)
        }),
    ];
    for (name, back) in backs {
        input.press(&[XInput::RETURN]);
        wait("Enter opens the playlist form", || {
            shown(FORM).is_some() && shown(WELCOME).is_none()
        });
        back();
        wait(&format!("{name} goes back to the welcome screen"), || {
            shown(WELCOME).is_some() && shown(FORM).is_none()
        });
    }
    drop(cleanup);
}

// GTK/NSH state is process-local. Even `--ignored` without an exact filter must
// give each scenario a fresh process rather than initialize GTK twice.
fn isolated_native(name: &str) -> bool {
    const CHILD: &str = "IPTV_NATIVE_TEST_CHILD";
    if let Ok(child) = std::env::var(CHILD) {
        assert_eq!(child, name, "native scenario identity");
        std::fs::write(std::env::var_os("IPTV_NATIVE_TEST_MARKER").unwrap(), name).unwrap();
        return true;
    }
    let directory = tempfile::tempdir().unwrap();
    let marker = directory.path().join("ran");
    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
    if name == "native_gtk_player_shares_pip_frames_and_recreates_only_after_context_loss" {
        command
            .env_remove("IPTV_RS_PLAYBACK_STATS")
            .env("XDG_RUNTIME_DIR", directory.path())
            .env("HYPRLAND_INSTANCE_SIGNATURE", HYPRLAND_FIXTURE);
    }
    let status = command
        .args([
            name,
            "--ignored",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, name)
        .env("IPTV_NATIVE_TEST_MARKER", &marker)
        .status()
        .unwrap();
    assert!(status.success(), "native scenario failed: {name}");
    assert!(marker.exists(), "native scenario did not run: {name}");
    false
}

// Declared before the view cleanup so unwinding stops the UI before its native
// recording executor, and both stop before the synthetic HOME is removed.
struct RecordingHost(std::path::PathBuf);
impl Drop for RecordingHost {
    fn drop(&mut self) {
        let stopped = iptv_runtime::recordings::host::stop_background_host(&self.0);
        assert!(
            stopped || std::thread::panicking(),
            "synthetic native host did not stop"
        );
    }
}
