//! Debug-only chunk loading for trusted local views and the verified gallery.
//!
//! `launch_view.py --dev-reload` makes a private folder holding the startup
//! `Plugin.js`. `reload_view.py` later renames an approved record into it as
//! `reload`: the build's lowercase SHA-256, a newline and its exact bytes. The
//! digest here catches damage. Approval happened in that tool, and anyone who
//! can write the folder is already this user.
use std::ffi::OsString;
use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, Weak};
use std::time::Duration;

const MAX_PLUGIN: usize = 5 * 1024 * 1024; // Same limit as the startup view.
const HEADER: usize = 65;
const POLL: Duration = Duration::from_millis(250);

type Stamp = (u64, u64, i64, i64);

pub struct Reloads {
    folder: PathBuf,
    startup: String,
    state: Mutex<State>,
}

struct State {
    owner: Weak<()>,
    next: u32,
    digest: String,
    seen: Option<Stamp>,
}

#[derive(Debug, PartialEq)]
enum Step {
    Wait,
    Kept(&'static str),
    Build(String),
    Closed,
}

fn digest(bytes: &[u8]) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    digest.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn private_folder(folder: &Path) -> bool {
    // SAFETY: geteuid has no preconditions.
    let user = unsafe { libc::geteuid() };
    folder
        .symlink_metadata()
        .is_ok_and(|m| m.is_dir() && m.uid() == user && m.mode() & 0o7777 == 0o700)
}

impl Reloads {
    /// The session the launcher set up, or `None` for an ordinary launch.
    /// `startup` is the view this process starts with.
    pub fn from_environment(startup: &str) -> Option<Self> {
        let variable = |name| std::env::var_os(name);
        if variable("PATINA_TRUST_LOCAL_VIEW")? != "1" {
            return None;
        }
        Self::open(
            variable("PATINA_DEV_RELOAD_DIR")?,
            &PathBuf::from(variable("PATINA_LOCAL_VIEW")?),
            startup,
        )
    }

    fn open(folder: OsString, view: &Path, startup: &str) -> Option<Self> {
        let folder = PathBuf::from(folder);
        if !folder.is_absolute() || view != folder.join("Plugin.js") || !private_folder(&folder) {
            eprintln!("plugin reload: off, the session folder is not valid");
            return None;
        }
        let startup = digest(startup.as_bytes());
        Some(Self {
            folder,
            startup: startup.clone(),
            state: Mutex::new(State {
                owner: Weak::new(),
                next: 1,
                digest: startup,
                seen: None,
            }),
        })
    }

    /// Answers the shell's import of `PluginReload-<n>.js`, in order, once a
    /// new approved build arrives. Waits until then, so call it off the main
    /// thread. An error ends reloading and keeps the current view.
    /// The engine sink owns the only strong reference. Its disappearance
    /// cancels a pending import even while the launcher's folder survives.
    pub fn load(&self, id: &str, owner: &Weak<()>) -> Result<String, String> {
        let closed = || Err("reload session closed".to_owned());
        loop {
            // The lock is not held while sleeping.
            let step = {
                let Ok(mut state) = self.state.lock() else {
                    return closed();
                };
                if owner.strong_count() == 0 {
                    return closed();
                }
                if !state.owner.ptr_eq(owner) {
                    if state.owner.strong_count() != 0 {
                        return Err("another engine owns the session".to_owned());
                    }
                    state.owner = owner.clone();
                    state.next = 1;
                    state.digest.clone_from(&self.startup);
                    state.seen = None;
                }
                if id != format!("PluginReload-{}.js", state.next) {
                    return Err("not a reload".to_owned());
                }
                self.step(&mut state)
            };
            match step {
                Step::Wait => std::thread::sleep(POLL),
                Step::Kept(reason) => eprintln!("plugin reload: {reason}, view kept"),
                Step::Build(source) => return Ok(source),
                Step::Closed => return closed(),
            }
        }
    }

    fn step(&self, state: &mut State) -> Step {
        if !private_folder(&self.folder) {
            return Step::Closed;
        }
        let path = self.folder.join("reload");
        let Ok(listed) = path.symlink_metadata() else {
            return Step::Wait;
        };
        let stamp = |m: &std::fs::Metadata| (m.ino(), m.len(), m.ctime(), m.ctime_nsec());
        if state.seen == Some(stamp(&listed)) {
            return Step::Wait;
        }
        // Each record is judged once. A better one arrives as a new file.
        state.seen = Some(stamp(&listed));
        let file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(path);
        let Ok(file) = file else {
            return Step::Kept("the record cannot be opened");
        };
        let Ok(meta) = file.metadata() else {
            return Step::Kept("the record cannot be read");
        };
        // Replaced since it was listed: judge the new one next time.
        if state.seen != Some(stamp(&meta)) {
            state.seen = None;
            return Step::Wait;
        }
        // SAFETY: geteuid has no preconditions.
        let user = unsafe { libc::geteuid() };
        if !meta.is_file()
            || meta.uid() != user
            || meta.mode() & 0o7777 != 0o400
            || meta.nlink() != 1
        {
            return Step::Kept("the record is not a private file");
        }
        let mut record = Vec::new();
        let limit = (HEADER + MAX_PLUGIN + 1) as u64;
        if file.take(limit).read_to_end(&mut record).is_err() {
            return Step::Kept("the record cannot be read");
        }
        match parse(record) {
            Err(reason) => Step::Kept(reason),
            Ok((name, _)) if name == state.digest => Step::Kept("this build is already loaded"),
            Ok((name, source)) => {
                eprintln!("plugin reload {}: loading {}", state.next, &name[..12]);
                state.next += 1;
                state.digest = name;
                Step::Build(source)
            }
        }
    }
}

fn parse(mut record: Vec<u8>) -> Result<(String, String), &'static str> {
    if record.len() <= HEADER || record[HEADER - 1] != b'\n' {
        return Err("the record is malformed");
    }
    if record.len() > HEADER + MAX_PLUGIN {
        return Err("the build is too large");
    }
    let source = record.split_off(HEADER);
    record.pop();
    let actual = digest(&source);
    if record != actual.as_bytes() {
        return Err("the record is damaged");
    }
    let source = String::from_utf8(source).map_err(|_| "the build is not UTF-8")?;
    Ok((actual, source))
}

/// The verified guide gallery: a bounded subprocess over the embedded catalog,
/// and a startup journal that stops a guide from breaking every launch.
mod gallery {
    use super::digest;
    use std::io::{Read, Seek, Write};
    use std::os::unix::{fs::OpenOptionsExt, process::CommandExt};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::sync::{Mutex, PoisonError, TryLockError, Weak};
    use std::time::{Duration, Instant};

    pub(super) const MAX_CHUNK: u64 = 2 * 1024 * 1024;
    pub(super) const MAX_MEMORY: u64 = 512 * 1024 * 1024;
    const DEADLINE: Duration = Duration::from_secs(30);
    const POLL: Duration = Duration::from_millis(30);
    /// Automatic starts one build may leave unconfirmed before it is paused.
    const STARTS: u8 = 2;
    /// Not a guide: the shell stays on the built-in one.
    pub(super) const PAUSED: &str = "export const api = 0; export const paused = true;";

    type Worker = Box<dyn Fn(&str) -> Command + Send + Sync>;

    pub struct Gallery {
        worker: Worker,
        journal: PathBuf,
        safe_mode: bool,
        /// One worker at a time, however many imports are waiting.
        turn: Mutex<()>,
        /// The restored build that has not drawn yet, and its engine.
        restored: Mutex<Option<(Weak<()>, String)>>,
    }

    fn failed() -> String {
        "gallery unavailable".to_owned()
    }

    fn worker(request: &str) -> Command {
        let mut command = Command::new("/usr/bin/python3");
        command.args([
            "-I",
            "-S",
            "-c",
            include_str!("../../../../../tools/screen-sdk/dev/gallery.py"),
            request,
            include_str!("../../../../../tools/screen-sdk/dev/gallery.json"),
        ]);
        command
    }

    /// `Gallery-<name>[-<n>].js` without its number. The engine keeps every
    /// chunk it has loaded, so the shell numbers a request it repeats.
    fn name(id: &str) -> Option<&str> {
        let name = id.strip_prefix("Gallery-")?.strip_suffix(".js")?;
        let name = match name.rsplit_once('-') {
            Some((name, n))
                if (1..=9).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()) =>
            {
                name
            }
            _ => name,
        };
        let plain = |b: u8| b.is_ascii_lowercase() || b == b'-';
        (id.len() <= 48 && !name.is_empty() && name.bytes().all(plain)).then_some(name)
    }

    /// The kernel enforces these even if this process stops or dies.
    pub(super) fn confine(command: &mut Command) {
        let confine = || {
            for (resource, limit) in [
                (libc::RLIMIT_FSIZE, MAX_CHUNK + 1),
                (libc::RLIMIT_AS, MAX_MEMORY),
                (libc::RLIMIT_CORE, 0),
            ] {
                let limit = libc::rlimit {
                    rlim_cur: limit,
                    rlim_max: limit,
                };
                // SAFETY: `limit` is a valid rlimit for the call to read.
                if unsafe { libc::setrlimit(resource, &limit) } != 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            // The thread that starts the worker also waits for it.
            // SAFETY: this option takes only a signal number.
            if unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) } != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        };
        // SAFETY: the hook makes only async-signal-safe system calls and does
        // not allocate.
        unsafe { command.pre_exec(confine) };
    }

    /// The worker's whole output. It is killed once `owner` has gone or
    /// `deadline` has passed.
    pub(super) fn run(
        mut command: Command,
        owner: &Weak<()>,
        deadline: Instant,
    ) -> Result<String, String> {
        let mut output = tempfile::tempfile().map_err(|_| failed())?;
        confine(&mut command);
        let mut child = command
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(output.try_clone().map_err(|_| failed())?)
            .spawn()
            .map_err(|_| failed())?;
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => break,
                Ok(Some(_)) => return Err(failed()),
                Ok(None) if owner.strong_count() > 0 && Instant::now() < deadline => {
                    std::thread::sleep(POLL)
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(failed());
                }
            }
        }
        output.rewind().map_err(|_| failed())?;
        let mut source = String::new();
        output
            .take(MAX_CHUNK + 1)
            .read_to_string(&mut source)
            .map_err(|_| failed())?;
        if source.len() as u64 > MAX_CHUNK {
            return Err(failed());
        }
        Ok(source)
    }

    impl Gallery {
        /// `PATINA_GUIDE_SAFE_MODE=1` starts in the built-in guide once and
        /// keeps the saved choice.
        pub fn from_environment() -> Option<Self> {
            let set = |name| std::env::var_os(name).filter(|value| !value.is_empty());
            // The same folder as gallery.py, beside its cache.
            let data = set("XDG_DATA_HOME")
                .map(PathBuf::from)
                .or_else(|| Some(PathBuf::from(set("HOME")?).join(".local/share")))?;
            Some(Self::new(
                Box::new(worker),
                &data.join("iptv-rs"),
                set("PATINA_GUIDE_SAFE_MODE").is_some_and(|value| value == "1"),
            ))
        }

        pub(super) fn new(worker: Worker, data: &Path, safe_mode: bool) -> Self {
            Self {
                worker,
                journal: data.join("guide-gallery-start"),
                safe_mode,
                turn: Mutex::new(()),
                restored: Mutex::new(None),
            }
        }

        /// Answers one gallery import. Waits, so call it off the main thread.
        /// Paths, digests and limits stay host-owned.
        pub fn load(&self, id: &str, owner: &Weak<()>) -> Result<String, String> {
            let name = name(id).ok_or("unknown gallery request")?;
            let deadline = Instant::now() + DEADLINE;
            let _turn = loop {
                if owner.strong_count() == 0 || Instant::now() >= deadline {
                    return Err(failed());
                }
                match self.turn.try_lock() {
                    Ok(turn) => break turn,
                    Err(TryLockError::Poisoned(turn)) => break turn.into_inner(),
                    Err(TryLockError::WouldBlock) => std::thread::sleep(POLL),
                }
            };
            if name == "ready" {
                return self.confirm(owner);
            }
            let restore = name.strip_prefix("restore-");
            if restore.is_some() && self.safe_mode {
                eprintln!("guide gallery: safe mode, starting with the built-in guide");
                return Ok(PAUSED.to_owned());
            }
            let request = match restore {
                Some(guide) => format!("Gallery-cached-{guide}.js"),
                None => format!("Gallery-{name}.js"),
            };
            let source = run((self.worker)(&request), owner, deadline)?;
            // The worker can finish just as its engine goes. Its answer will never
            // run, so it must not count as a start.
            if owner.strong_count() == 0 {
                return Err(failed());
            }
            let build = digest(source.as_bytes());
            let starts = self.starts(&build);
            if restore.is_none() {
                // Chosen by hand, so it gets a fresh set of starts.
                if starts > 0 {
                    std::fs::remove_file(&self.journal).map_err(|_| failed())?;
                }
                return Ok(source);
            }
            // Counted before any of its code runs. If that cannot be saved,
            // a broken guide could not be paused later.
            if starts >= STARTS || self.record(&build, starts + 1).is_err() {
                eprintln!("guide gallery: the saved guide is paused, using the built-in guide");
                return Ok(PAUSED.to_owned());
            }
            *self.restored() = Some((owner.clone(), build));
            Ok(source)
        }

        /// The restored guide drew, so its next start is trusted again.
        fn confirm(&self, owner: &Weak<()>) -> Result<String, String> {
            let mut restored = self.restored();
            let Some((_, build)) = restored.as_ref().filter(|(engine, _)| engine.ptr_eq(owner))
            else {
                return Err("unknown gallery request".to_owned());
            };
            if self.starts(build) > 0 {
                std::fs::remove_file(&self.journal).map_err(|_| failed())?;
            }
            *restored = None;
            Ok("export {};".to_owned())
        }

        fn restored(&self) -> std::sync::MutexGuard<'_, Option<(Weak<()>, String)>> {
            self.restored.lock().unwrap_or_else(PoisonError::into_inner)
        }

        /// Unconfirmed starts of `build`: the journal is its digest and a digit.
        fn starts(&self, build: &str) -> u8 {
            let mut journal = String::new();
            let read = std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
                .open(&self.journal)
                .and_then(|file| file.take(80).read_to_string(&mut journal));
            match (read, journal.trim_end().split_once(' ')) {
                (Ok(_), Some((name, starts))) if name == build => starts.parse().unwrap_or(STARTS),
                _ => 0,
            }
        }

        fn record(&self, build: &str, starts: u8) -> std::io::Result<()> {
            let folder = self.journal.parent().ok_or(std::io::ErrorKind::NotFound)?;
            // Private (0600) and complete before it takes the journal's name.
            let mut next = tempfile::NamedTempFile::new_in(folder)?;
            writeln!(next, "{build} {starts}")?;
            next.as_file().sync_all()?;
            next.persist(&self.journal)?;
            Ok(())
        }
    }
}
pub use gallery::Gallery;

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    struct Session {
        folder: tempfile::TempDir,
        reloads: Reloads,
    }

    fn session() -> Session {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path();
        std::fs::set_permissions(path, PermissionsExt::from_mode(0o700)).unwrap();
        let reloads = Reloads::open(path.into(), &path.join("Plugin.js"), "A").unwrap();
        Session { folder, reloads }
    }

    impl Session {
        fn submit(&self, record: &[u8], mode: u32) {
            let next = self.folder.path().join("next");
            std::fs::write(&next, record).unwrap();
            std::fs::set_permissions(&next, PermissionsExt::from_mode(mode)).unwrap();
            std::fs::rename(next, self.folder.path().join("reload")).unwrap();
        }

        fn step(&self) -> Step {
            self.reloads.step(&mut self.reloads.state.lock().unwrap())
        }
    }

    fn record(source: &str) -> Vec<u8> {
        format!("{}\n{source}", digest(source.as_bytes())).into_bytes()
    }

    #[test]
    fn each_approved_build_is_delivered_once() {
        let session = session();
        assert_eq!(session.step(), Step::Wait);
        session.submit(&record("B"), 0o400);
        assert_eq!(session.step(), Step::Build("B".into()));
        assert_eq!(session.step(), Step::Wait);
        // Back to the startup build, by a new explicit approval.
        session.submit(&record("A"), 0o400);
        assert_eq!(session.step(), Step::Build("A".into()));
    }

    #[test]
    fn a_bad_record_is_refused_once_and_the_next_good_one_loads() {
        let mut damaged = record("B");
        *damaged.last_mut().unwrap() = b'C';
        let mut upper = record("B");
        upper[..64].make_ascii_uppercase();
        let large = record(&"x".repeat(MAX_PLUGIN + 1));
        let binary = [digest(b"\xff").as_bytes(), b"\n\xff"].concat();
        for (bytes, mode) in [
            (damaged, 0o400),
            (upper, 0o400),
            (large, 0o400),
            (binary, 0o400),
            (Vec::new(), 0o400),
            (record("B")[..65].to_vec(), 0o400),
            (record("B"), 0o600),
            (record("A"), 0o400), // Already loaded.
        ] {
            let session = session();
            session.submit(&bytes, mode);
            assert!(matches!(session.step(), Step::Kept(_)), "mode {mode:o}");
            assert_eq!(session.step(), Step::Wait);
            session.submit(&record("B"), 0o400);
            assert_eq!(session.step(), Step::Build("B".into()));
        }
    }

    #[test]
    fn links_and_open_folders_are_refused() {
        let linked = session();
        let target = tempfile::NamedTempFile::new().unwrap();
        symlink(target.path(), linked.folder.path().join("reload")).unwrap();
        assert!(matches!(linked.step(), Step::Kept(_)));
        linked.submit(&record("B"), 0o400);
        assert_eq!(linked.step(), Step::Build("B".into()));

        let open = session();
        let path = open.folder.path();
        std::fs::set_permissions(path, PermissionsExt::from_mode(0o755)).unwrap();
        assert_eq!(open.step(), Step::Closed);
        assert!(Reloads::open(path.into(), &path.join("Plugin.js"), "A").is_none());
    }

    #[test]
    fn a_stopped_engine_cannot_consume_the_next_engines_record() {
        use std::sync::Arc;

        let session = session();
        let first = Arc::new(());
        let old = Arc::downgrade(&first);
        let next = Arc::new(());
        let new = Arc::downgrade(&next);
        let load = |id, owner| session.reloads.load(id, owner);

        session.submit(&record("B"), 0o400);
        assert_eq!(load("PluginReload-1.js", &old), Ok("B".into()));
        session.submit(&record("C"), 0o400);
        assert!(load("PluginReload-1.js", &new).is_err());
        drop(first);
        assert!(load("PluginReload-2.js", &old).is_err());
        assert_eq!(load("PluginReload-1.js", &new), Ok("C".into()));
    }

    #[test]
    fn only_the_next_import_is_answered_and_a_closed_session_ends_it() {
        let session = session();
        session.submit(&record("B"), 0o400);
        let sink = std::sync::Arc::new(());
        let owner = std::sync::Arc::downgrade(&sink);
        assert!(session.reloads.load("Plugin.js", &owner).is_err());
        assert!(session.reloads.load("PluginReload-2.js", &owner).is_err());
        assert_eq!(
            session.reloads.load("PluginReload-1.js", &owner),
            Ok("B".into())
        );
        assert!(session.reloads.load("PluginReload-1.js", &owner).is_err());
        let Session { folder, reloads } = session;
        folder.close().unwrap();
        assert!(reloads.load("PluginReload-2.js", &owner).is_err());
    }

    /// A gallery whose worker is a shell script. `$1` is the request and
    /// `$2` the data folder, which outlives the gallery.
    fn gallery(script: &'static str, data: &Path) -> Gallery {
        let folder = data.to_owned();
        let worker = move |request: &str| {
            let mut command = std::process::Command::new("/bin/sh");
            command.args(["-c", script, "sh", request]).arg(&folder);
            command
        };
        Gallery::new(Box::new(worker), data, false)
    }

    const ECHO: &str = r#"printf %s "$1""#;

    fn later() -> std::time::Instant {
        std::time::Instant::now() + iptv_net::testing::scaled_duration(Duration::from_secs(600))
    }

    #[test]
    fn gallery_requests_are_named_and_numbered() {
        let data = tempfile::tempdir().unwrap();
        let gallery = gallery(ECHO, data.path());
        let engine = std::sync::Arc::new(());
        let owner = std::sync::Arc::downgrade(&engine);
        for (id, request) in [
            ("Gallery-index.js", "Gallery-index.js"),
            ("Gallery-cached-uhf.js", "Gallery-cached-uhf.js"),
            ("Gallery-remove-uhf-2.js", "Gallery-remove-uhf.js"),
            ("Gallery-uhf-123456789.js", "Gallery-uhf.js"),
        ] {
            assert_eq!(gallery.load(id, &owner), Ok(request.into()));
        }
        // An answer would be the script's output, so a refusal ran no worker.
        for id in [
            "Plugin.js",
            "Gallery-",
            "Gallery-.js",
            "Gallery-1.js",
            "Gallery-uhf",
            "Gallery-UHF.js",
            "Gallery-../uhf.js",
            "Gallery-uhf.js\n",
            "Gallery-uhf-1234567890.js",
            "Gallery-uhf-1-2.js",
            &format!("Gallery-{}.js", "a".repeat(40)),
            // Nothing was restored, so nothing can be confirmed.
            "Gallery-ready.js",
        ] {
            let refused = Err("unknown gallery request".into());
            assert_eq!(gallery.load(id, &owner), refused, "{id}");
        }
    }

    #[test]
    fn a_failing_or_unreadable_gallery_worker_is_refused() {
        let data = tempfile::tempdir().unwrap();
        let engine = std::sync::Arc::new(());
        let owner = std::sync::Arc::downgrade(&engine);
        for script in [
            "printf partial; exit 1",
            r"printf '\377'",
            "kill -9 $$",
            "head -c 2097153 /dev/zero",
        ] {
            let result = gallery(script, data.path()).load("Gallery-uhf.js", &owner);
            assert_eq!(result, Err("gallery unavailable".into()), "{script}");
        }
        let whole = gallery("head -c 2097152 /dev/zero", data.path());
        assert_eq!(whole.load("Gallery-uhf.js", &owner).unwrap().len(), 2097152);
    }

    #[test]
    fn the_kernel_bounds_a_gallery_worker() {
        let data = tempfile::tempdir().unwrap();
        let engine = std::sync::Arc::new(());
        let owner = std::sync::Arc::downgrade(&engine);
        let memory = gallery("ulimit -v", data.path()).load("Gallery-uhf.js", &owner);
        let limit = gallery::MAX_MEMORY / 1024;
        assert_eq!(memory.unwrap().trim(), limit.to_string());
        let flood = gallery(r#"head -c 8000000 /dev/zero >"$2/flood""#, data.path());
        assert!(flood.load("Gallery-uhf.js", &owner).is_err());
        let written = std::fs::metadata(data.path().join("flood")).unwrap().len();
        assert_eq!(written, gallery::MAX_CHUNK + 1);
    }

    #[test]
    fn a_gallery_worker_dies_with_the_thread_that_waits_for_it() {
        use std::os::unix::process::ExitStatusExt;
        let started = std::thread::spawn(|| {
            let mut command = std::process::Command::new("sleep");
            command.arg("60");
            gallery::confine(&mut command);
            command.spawn().unwrap()
        });
        let status = started.join().unwrap().wait().unwrap();
        assert_eq!(status.signal(), Some(libc::SIGKILL));
    }

    #[test]
    fn a_stuck_gallery_worker_is_killed_when_its_engine_goes_or_time_runs_out() {
        // The script names its process, then hangs as that same process.
        const STUCK: &str = r#"echo $$ >"$1"; exec sleep 600"#;
        let data = tempfile::tempdir().unwrap();
        let pipe = data.path().join("pid");
        let name = std::ffi::CString::new(pipe.to_str().unwrap()).unwrap();
        // SAFETY: `name` is a valid C string for the call to read.
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        let mut command = std::process::Command::new("/bin/sh");
        command.args(["-c", STUCK, "sh"]).arg(&pipe);
        let engine = std::sync::Arc::new(());
        let owner = std::sync::Arc::downgrade(&engine);
        let load = std::thread::spawn(move || gallery::run(command, &owner, later()));
        // Opening the pipe waits for the script, so the worker is running.
        let pid: i32 = std::fs::read_to_string(&pipe)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        drop(engine);
        assert!(load.join().unwrap().is_err());
        // SAFETY: signal 0 only asks whether the process exists.
        assert_eq!(unsafe { libc::kill(pid, 0) }, -1);

        let engine = std::sync::Arc::new(());
        let owner = std::sync::Arc::downgrade(&engine);
        let mut command = std::process::Command::new("sleep");
        command.arg("600");
        assert!(gallery::run(command, &owner, std::time::Instant::now()).is_err());
    }

    #[test]
    fn a_guide_that_never_draws_is_paused_until_it_is_chosen_again() {
        let data = tempfile::tempdir().unwrap();
        // Every launch is a new process: a new gallery and a new engine.
        let launch = |script, ids: &[&str]| -> Vec<Result<String, String>> {
            let gallery = gallery(script, data.path());
            let engine = std::sync::Arc::new(());
            let owner = std::sync::Arc::downgrade(&engine);
            ids.iter().map(|id| gallery.load(id, &owner)).collect()
        };
        const RESTORE: &str = "Gallery-restore-uhf.js";
        const UPDATED: &str = r#"printf 'new %s' "$1""#;
        let guide = || Ok("Gallery-cached-uhf.js".to_owned());
        let paused = || Ok(gallery::PAUSED.to_owned());

        // Drawing clears the count, so a healthy guide is never paused.
        for _ in 0..4 {
            let answers = launch(ECHO, &[RESTORE, "Gallery-ready.js"]);
            assert_eq!(answers, [guide(), Ok("export {};".into())]);
        }
        assert_eq!(launch(ECHO, &[RESTORE]), [guide()]);
        assert_eq!(launch(ECHO, &[RESTORE]), [guide()]);
        assert_eq!(launch(ECHO, &[RESTORE]), [paused()]);
        // A paused guide did not start, so it cannot be confirmed.
        assert!(launch(ECHO, &[RESTORE, "Gallery-ready.js"])[1].is_err());
        assert_eq!(launch(ECHO, &[RESTORE]), [paused()]);
        // Choosing it by hand starts over.
        assert_eq!(launch(ECHO, &["Gallery-cached-uhf.js"]), [guide()]);
        assert_eq!(launch(ECHO, &[RESTORE]), [guide()]);
        assert_eq!(launch(ECHO, &[RESTORE]), [guide()]);
        assert_eq!(launch(ECHO, &[RESTORE]), [paused()]);
        // So does a different build of it.
        let updated = Ok("new Gallery-cached-uhf.js".to_owned());
        assert_eq!(launch(UPDATED, &[RESTORE]), [updated]);
    }

    #[test]
    fn a_start_is_not_counted_when_its_engine_goes_as_the_worker_finishes() {
        // The worker finishes only after its engine has gone. Usually the next
        // poll sees the finished worker, otherwise it kills it.
        const LAST: &str = r#"echo up >"$2/up"; read -r _ <"$2/down"; printf guide"#;
        for _ in 0..3 {
            let data = tempfile::tempdir().unwrap();
            for name in ["up", "down"] {
                let pipe = data.path().join(name);
                let pipe = std::ffi::CString::new(pipe.to_str().unwrap()).unwrap();
                // SAFETY: `pipe` is a valid C string for the call to read.
                assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
            }
            let gallery = gallery(LAST, data.path());
            let engine = std::sync::Arc::new(());
            let owner = std::sync::Arc::downgrade(&engine);
            let load = std::thread::spawn(move || gallery.load("Gallery-restore-uhf.js", &owner));
            std::fs::read_to_string(data.path().join("up")).unwrap();
            drop(engine);
            // Opened for reading too, so a killed worker cannot block this.
            let mut down = std::fs::OpenOptions::new();
            let down = down.read(true).write(true).open(data.path().join("down"));
            std::io::Write::write_all(&mut down.unwrap(), b"go\n").unwrap();
            let result = load.join().unwrap();
            assert_eq!(result, Err("gallery unavailable".into()));
            assert!(!data.path().join("guide-gallery-start").exists());
        }
    }

    #[test]
    fn only_the_engine_that_restored_a_guide_confirms_it() {
        let data = tempfile::tempdir().unwrap();
        let gallery = gallery(ECHO, data.path());
        let first = std::sync::Arc::new(());
        let next = std::sync::Arc::new(());
        let owner = std::sync::Arc::downgrade(&first);
        gallery.load("Gallery-restore-uhf.js", &owner).unwrap();
        let other = std::sync::Arc::downgrade(&next);
        assert!(gallery.load("Gallery-ready.js", &other).is_err());
        assert!(gallery.load("Gallery-ready.js", &owner).is_ok());
    }

    #[test]
    fn safe_mode_and_an_unwritable_journal_start_the_built_in_guide() {
        let data = tempfile::tempdir().unwrap();
        let engine = std::sync::Arc::new(());
        let owner = std::sync::Arc::downgrade(&engine);
        let echo = |request: &str| {
            let mut command = std::process::Command::new("printf");
            command.args(["%s", request]);
            command
        };
        let missing = data.path().join("missing");
        for (folder, safe_mode) in [(data.path(), true), (missing.as_path(), false)] {
            let gallery = Gallery::new(Box::new(echo), folder, safe_mode);
            let restored = gallery.load("Gallery-restore-uhf.js", &owner);
            assert_eq!(restored, Ok(gallery::PAUSED.into()));
            // Guides can still be chosen by hand.
            let chosen = gallery.load("Gallery-cached-uhf.js", &owner);
            assert_eq!(chosen, Ok("Gallery-cached-uhf.js".into()));
        }
        // Neither launch counted against the guide.
        assert_eq!(std::fs::read_dir(data.path()).unwrap().count(), 0);
    }
}
