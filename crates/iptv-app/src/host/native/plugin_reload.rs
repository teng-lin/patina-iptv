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

/// Load an approved gallery chunk on the native worker, using a bounded
/// subprocess and the embedded catalog. Paths and digests stay host-owned.
#[cfg(patina_dev_reload)]
pub fn gallery_chunk(id: &str, owner: &Weak<()>) -> Result<String, String> {
    if !id.starts_with("Gallery-") || id.len() > 48 {
        return Err("unknown gallery request".to_owned());
    }
    use std::io::Seek;
    use std::time::Instant;
    let failed = || "gallery unavailable".to_owned();
    let mut output = tempfile::tempfile().map_err(|_| failed())?;
    let mut child = std::process::Command::new("/usr/bin/python3")
        .args([
            "-I",
            "-S",
            "-c",
            include_str!("../../../../../tools/screen-sdk/dev/gallery.py"),
            id,
            include_str!("../../../../../tools/screen-sdk/dev/gallery.json"),
        ])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .stdout(output.try_clone().map_err(|_| failed())?)
        .spawn()
        .map_err(|_| failed())?;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return Err(failed()),
            Ok(None) if owner.strong_count() > 0 && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(30))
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
        .take(2_097_153)
        .read_to_string(&mut source)
        .map_err(|_| failed())?;
    if source.len() > 2_097_152 {
        return Err(failed());
    }
    Ok(source)
}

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
}
