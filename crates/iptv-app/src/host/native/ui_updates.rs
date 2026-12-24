//! What the desktop host adds to NSH's signed UI packages so that every
//! failure ends on a verified, compatible UI. NSH alone verifies packages,
//! picks what runs and puts a new one on trial. State is kept by file name
//! in the channel's updates directory, so each step is one atomic rename:
//!
//! - `trying.nshpkg` (NSH's): on trial. NSH deletes it at the next launch;
//! - `healthy.nshpkg` (this host's): proved healthy, not installed yet. NSH
//!   never touches it, so a promotion cut short is finished at a launch;
//! - `current.nshpkg` (NSH's): installed. It is replaced before NSH's trust
//!   state advances, so the state never refuses the package it relies on;
//! - `trust-backup/`: a synced copy of the trust state. It takes a new build
//!   before `trust/` does, so restoring it never lowers the accepted build.
use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

use nsh_engine::{
    AppError, AppErrorKind, Bundle, Trial,
    updates::{CURRENT, TRYING, package_to_run, updates_dir},
};
use nsh_package::{PackageReceipt, PublicKey, TrustStore};

/// A package that proved healthy and is not installed yet.
pub const HEALTHY: &str = "healthy.nshpkg";
/// NSH's trust state and this host's copy of it.
pub const TRUST: &str = "trust";
pub const TRUST_BACKUP: &str = "trust-backup";
pub const TRUST_STATE: &str = "nsh-trust.json";

/// The UI to run.
#[derive(Debug)]
pub struct Selected {
    pub bundle: Bundle,
    /// The package's assets, `None` for the embedded UI.
    pub assets: Option<PathBuf>,
}

/// Picks the UI to run: `shipped`, or a newer signed package. `config` is the
/// validated build-time configuration and `shown` whether the UI's main screen
/// mounted. The caller holds the channel's lock while the UI runs.
pub fn select(mut shipped: Bundle, config: &[u8], support: &Path, shown: fn() -> bool) -> Selected {
    let channel = Channel::read(config, support).and_then(|channel| {
        channel.recover()?;
        Ok(channel)
    });
    let channel = match channel {
        Ok(channel) => channel,
        Err(error) => {
            // The embedded UI is always compatible. Without its configuration
            // NSH offers no updates, which could only fail against this state.
            log::error!("UI updates are off, the embedded UI runs: {error}");
            return Selected {
                bundle: shipped,
                assets: None,
            };
        }
    };
    match package_to_run(&mut shipped, Some(config.to_vec()), Some(support)) {
        Some(run) => {
            let mut bundle = run.bundle;
            bundle.trial = bundle.trial.take().map(|nsh| {
                Arc::new(HostTrial {
                    channel,
                    nsh,
                    shown,
                    decided: Mutex::new(false),
                }) as Arc<dyn Trial>
            });
            Selected {
                bundle,
                assets: Some(run.assets),
            }
        }
        None => Selected {
            bundle: shipped,
            assets: None,
        },
    }
}

#[derive(Debug)]
struct Channel {
    dir: PathBuf,
    id: String,
    build: u64,
    roots: Vec<PublicKey>,
}

impl Channel {
    fn read(config: &[u8], support: &Path) -> Result<Self, String> {
        let config: serde_json::Value = serde_json::from_slice(config).map_err(text)?;
        let id = config["id"].as_str().ok_or("missing channel id")?;
        let roots = config["packages"]["roots"]
            .as_array()
            .ok_or("missing package roots")?;
        Ok(Self {
            dir: updates_dir(support, id),
            id: id.to_owned(),
            build: config["build"].as_u64().ok_or("missing shipped build")?,
            roots: roots
                .iter()
                .map(|root| PublicKey::from_base64(root.as_str().unwrap_or_default()))
                .collect::<Result<_, _>>()
                .map_err(text)?,
        })
    }

    /// Repairs what an interrupted launch left. An error means that the trust
    /// state is lost: no package may run or be downloaded without it.
    fn recover(&self) -> Result<(), String> {
        self.restore_trust()?;
        if self.dir.join(HEALTHY).exists()
            && let Err(error) = self.promote()
        {
            log::error!("the healthy UI package is not installed yet: {error}");
        }
        if let Err(error) = self.settle() {
            log::error!("cannot update the UI trust state: {error}");
        }
        Ok(())
    }

    fn state(&self, store: &str) -> PathBuf {
        self.dir.join(store).join(TRUST_STATE)
    }

    fn trust(&self, store: &str) -> Result<TrustStore, String> {
        let mut trust = TrustStore::open(self.dir.join(store)).map_err(text)?;
        for root in &self.roots {
            trust.add_root(*root);
        }
        Ok(trust)
    }

    /// NSH reads a missing state as a new one and refuses every package with a
    /// damaged one. Neither may drop the accepted build, so without a good
    /// copy a damaged state stays as it is.
    fn restore_trust(&self) -> Result<(), String> {
        let missing = !self.state(TRUST).exists();
        let damage = match self.trust(TRUST) {
            Ok(_) if !missing => return Ok(()),
            Ok(_) if !self.state(TRUST_BACKUP).exists() => return Ok(()),
            Ok(_) => "missing".to_owned(),
            Err(error) => error,
        };
        if !self.state(TRUST_BACKUP).exists() {
            return Err(format!("trust state: {damage}, and it has no copy"));
        }
        self.trust(TRUST_BACKUP)
            .map_err(|error| format!("trust state: {damage}, its copy: {error}"))?;
        self.copy_state(TRUST_BACKUP, TRUST)?;
        log::warn!("restored the UI trust state from its copy ({damage})");
        Ok(())
    }

    /// Installs `healthy.nshpkg`. The package that runs without it stays
    /// installed and accepted until the rename replaces it.
    fn promote(&self) -> Result<(), String> {
        let healthy = self.dir.join(HEALTHY);
        let Some(receipt) = self.verify(&healthy)? else {
            return fs::remove_file(&healthy).map_err(text);
        };
        self.back_up(Some(&receipt))?;
        fs::rename(&healthy, self.dir.join(CURRENT)).map_err(text)?;
        sync_dir(&self.dir)?;
        self.accept(TRUST, &receipt)?;
        log::info!("UI package build {} is installed", receipt.app.build);
        Ok(())
    }

    /// Accepts the installed package if a promotion ended before that, then
    /// brings the copy up to date.
    fn settle(&self) -> Result<(), String> {
        if !self.state(TRUST).exists() && !self.state(TRUST_BACKUP).exists() {
            return Ok(());
        }
        let accepted = |store| {
            self.trust(store)
                .map(|trust| trust.accepted_build(&self.id))
        };
        // A damaged copy counts as behind.
        if accepted(TRUST_BACKUP).unwrap_or(None) > accepted(TRUST)? {
            if self.dir.join(CURRENT).exists()
                && let Some(receipt) = self.verify(&self.dir.join(CURRENT))?
            {
                self.accept(TRUST, &receipt)?;
            }
            return Ok(());
        }
        if fs::read(self.state(TRUST)).ok() != fs::read(self.state(TRUST_BACKUP)).ok() {
            self.back_up(None)?;
        }
        Ok(())
    }

    /// Copies the trust state, with `next` already accepted in the copy.
    fn back_up(&self, next: Option<&PackageReceipt>) -> Result<(), String> {
        if self.state(TRUST).exists() {
            self.copy_state(TRUST, TRUST_BACKUP)?;
        }
        next.map_or(Ok(()), |receipt| self.accept(TRUST_BACKUP, receipt))
    }

    fn accept(&self, store: &str, receipt: &PackageReceipt) -> Result<(), String> {
        self.trust(store)?.accept_receipt(receipt).map_err(text)?;
        sync_file(&self.state(store))?;
        sync_dir(&self.dir.join(store))
    }

    fn copy_state(&self, from: &str, to: &str) -> Result<(), String> {
        let (dir, state) = (self.dir.join(to), self.state(to));
        let partial = state.with_extension("json.part");
        fs::create_dir_all(&dir).map_err(text)?;
        fs::copy(self.state(from), &partial).map_err(text)?;
        sync_file(&partial)?;
        fs::rename(&partial, &state).map_err(text)?;
        sync_dir(&dir)
    }

    /// Verifies a package as NSH does before it runs one. `None`: refused.
    fn verify(&self, path: &Path) -> Result<Option<PackageReceipt>, String> {
        let bytes = fs::read(path).map_err(text)?;
        let refused = match self
            .trust(TRUST)?
            .verify(&bytes, nsh_engine::BYTECODE_VERSION)
        {
            Ok(package) if package.app.id != self.id => "it is for another channel".to_owned(),
            Ok(package) if package.app.build <= self.build => {
                "the embedded UI is as new".to_owned()
            }
            Ok(package) => return Ok(Some(package.receipt())),
            Err(error) => error.to_string(),
        };
        log::warn!("UI package {} refused: {refused}", path.display());
        Ok(None)
    }
}

/// NSH's trial, which also counts a UI that shows nothing as healthy.
#[derive(Debug)]
struct HostTrial {
    channel: Channel,
    nsh: Arc<dyn Trial>,
    shown: fn() -> bool,
    /// The first verdict stands. A second one waits for it to finish, so
    /// quitting cannot cut an installation short.
    decided: Mutex<bool>,
}

impl HostTrial {
    fn decide(&self, verdict: impl FnOnce()) {
        let mut decided = self.decided.lock().unwrap_or_else(PoisonError::into_inner);
        if !std::mem::replace(&mut *decided, true) {
            verdict();
        }
    }
}

impl Trial for HostTrial {
    fn healthy(&self) {
        self.decide(|| {
            if !(self.shown)() {
                self.nsh.failed(&AppError::new(
                    AppErrorKind::Load,
                    "the UI never showed its main screen",
                ));
                return;
            }
            let dir = &self.channel.dir;
            // From here on a launch finishes the installation. Before, it
            // goes back to the installed package, which is still accepted.
            let installed = fs::rename(dir.join(TRYING), dir.join(HEALTHY))
                .map_err(text)
                .and_then(|()| sync_dir(dir))
                .and_then(|()| self.channel.promote());
            if let Err(error) = installed {
                log::error!("the healthy UI package is not installed yet: {error}");
            }
        });
    }

    fn failed(&self, error: &AppError) {
        self.decide(|| self.nsh.failed(error));
    }
}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn sync_file(path: &Path) -> Result<(), String> {
    // Windows syncs only through a writable handle.
    let synced = File::options()
        .write(true)
        .open(path)
        .and_then(|file| file.sync_all());
    synced.map_err(text)
}

/// Makes the renames in `dir` durable. Windows has no equivalent.
fn sync_dir(dir: &Path) -> Result<(), String> {
    if cfg!(unix) {
        let synced: io::Result<()> = File::open(dir).and_then(|dir| dir.sync_all());
        return synced.map_err(text);
    }
    Ok(())
}
