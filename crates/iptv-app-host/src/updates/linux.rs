//! A viewer-confirmed full AppImage upgrade. The current process keeps running.
//! A deb, rpm or pacman install is shown the verified package and the command
//! that installs it: Patina never installs those itself.
use super::{Prompt, PromptAction, UpdatePrompts};
use iptv_core::message::key;
use iptv_runtime::Runtime;
use iptv_runtime::app_updates::ReleaseAsset;
use nsh_core::{element::pick_save_path, file_dialog::SaveDialog};
use std::rc::Rc;

pub(super) async fn update(
    owner: &Rc<Runtime>,
    prompts: &impl UpdatePrompts,
    asset: ReleaseAsset,
    summary: &str,
) {
    let image = owner.running_appimage().await;
    if prompts.cancelled() || !prompts.is_open() {
        return;
    }
    let resuming = image.is_some() && owner.pending_app_update_asset().as_ref() == Some(&asset);
    let answer = if resuming {
        // Choosing Install update for a retained replacement goes straight to confirmation.
        Some("replace")
    } else {
        let mut actions = vec![("save", key("Save as…")).into()];
        let description = if let Some(image) = &image {
            actions.push(("replace", key("Replace installed file")).into());
            format!("{summary}\n\n{}", image.path().display())
        } else {
            summary.to_owned()
        };
        prompts
            .ask(Prompt {
                title: key("Update AppImage"),
                description,
                actions,
                dismiss: key("Cancel"),
            })
            .await
    };
    if prompts.cancelled() {
        return;
    }
    if answer == Some("save") {
        let Some(name) = asset.url().rsplit('/').next() else {
            return;
        };
        let Ok(Some(destination)) = pick_save_path(SaveDialog::new().file_name(name)).await else {
            return;
        };
        if prompts.cancelled() {
            return;
        }
        let Some(parent) = destination.parent() else {
            return;
        };
        let can_save = owner.can_save_appimage(destination.clone()).await;
        if prompts.cancelled() {
            return;
        }
        if !can_save {
            return prompts.notify(key("Choose a writable location and a new file name."));
        }
        let directory = owner.stage_appimage(parent.to_owned()).await;
        if prompts.cancelled() {
            return;
        }
        let Some(directory) = directory else {
            return prompts.notify(key("Choose a writable location and a new file name."));
        };
        prompts.stage(key("Downloading…"));
        let file = owner.download_appimage(asset, directory).await;
        if prompts.cancelled() {
            return;
        }
        let Some(file) = file else {
            return prompts.notify(key("Update download failed. Try again."));
        };
        let commit = owner.begin_app_update_file_commit();
        let saved = owner.save_appimage(destination, file).await;
        drop(commit);
        if saved {
            prompts.notify(key("AppImage saved."));
        } else {
            prompts.notify(key("Choose a writable location and a new file name."));
        }
        return;
    }
    if answer != Some("replace") {
        return;
    }
    let Some(image) = image else { return };
    let recording = owner.wait_for_recording_background().await;
    if prompts.cancelled() {
        return;
    }
    if recording == iptv_runtime::model::RecordingBackground::Needed {
        return prompts.notify(key("Finish recording before installing the update."));
    }
    let Some(parent) = image.path().parent() else {
        return;
    };
    let file = if let Some(file) = owner.take_appimage(&asset) {
        Some(file)
    } else {
        let Some(directory) = owner.stage_appimage(parent.to_owned()).await else {
            return prompts.notify(key("Could not replace the AppImage. Try Save as…"));
        };
        if prompts.cancelled() {
            return;
        }
        prompts.stage(key("Downloading…"));
        owner.download_appimage(asset.clone(), directory).await
    };
    let Some(file) = file else {
        if prompts.cancelled() {
            return;
        }
        return prompts.notify(key(
            "Download failed. Try Save as… to choose another location.",
        ));
    };
    if prompts.cancelled() {
        return;
    }
    if !prompts.is_open() {
        owner.retain_appimage(asset, file);
        return;
    }
    if owner.recording_background_needed() {
        owner.retain_appimage(asset, file);
        return prompts.notify(key("Finish recording before installing the update."));
    }
    let confirm = prompts
        .ask(Prompt {
            title: key("Install update?"),
            description: image.path().display().to_string(),
            actions: vec![("install", key("Install update")).into()],
            dismiss: key("Close"),
        })
        .await;
    if prompts.cancelled() {
        return;
    }
    if confirm != Some("install") {
        owner.retain_appimage(asset, file);
        return;
    }
    if owner.recording_background_needed() {
        owner.retain_appimage(asset, file);
        return prompts.notify(key("Finish recording before installing the update."));
    }
    let commit = owner.begin_app_update_file_commit();
    let previous = owner.replace_appimage(image, file).await;
    drop(commit);
    let Some(previous) = previous else {
        return prompts.notify(key("Could not replace the AppImage. Try Save as…"));
    };
    const RESTART: &str = key("Restart Patina to use the update.");
    prompts
        .ask(Prompt {
            title: RESTART,
            description: format!(
                "{}\n{}",
                prompts.translate(key("Previous AppImage")),
                previous.display()
            ),
            actions: Vec::new(),
            dismiss: key("Close"),
        })
        .await;
    prompts.notify(RESTART);
}

/// The verified package for a deb, rpm or pacman install, and the command
/// that installs it. Patina never installs it itself: no PackageKit, no pkexec.
pub(crate) struct Instructions {
    url: String,
    sha256: String,
    command: String,
    summary: String,
}

impl Instructions {
    /// Only a system package the manifest authorized has instructions.
    pub(super) fn new(asset: &ReleaseAsset, summary: String) -> Option<Self> {
        let name = asset.url().rsplit('/').next()?;
        Some(Self {
            url: asset.url().to_owned(),
            sha256: asset.sha256().to_owned(),
            command: install_command(name)?,
            summary,
        })
    }

    pub(super) async fn show(self, prompts: &impl UpdatePrompts) {
        let description = format!(
            "{}\n\n{}\n{}\nSHA-256: {}\n\n{}\n{}",
            self.summary,
            prompts.translate(key("Download the verified package:")),
            self.url,
            self.sha256,
            prompts.translate(key(
                "Then, in a terminal in the folder you saved it to, run:"
            )),
            self.command,
        );
        let answer = prompts
            .ask(Prompt {
                title: key("Update available"),
                description,
                actions: vec![
                    PromptAction::CopyCommand(self.command),
                    ("download", key("Download package")).into(),
                ],
                dismiss: key("Close"),
            })
            .await;
        if prompts.cancelled() {
            return;
        }
        if answer == Some("download") {
            prompts.open_url(&self.url).await;
        }
    }
}

/// The command that installs the package file `name` from the current
/// directory, by its system's package manager.
fn install_command(name: &str) -> Option<String> {
    let manager = if name.ends_with(".deb") {
        "sudo apt install"
    } else if name.ends_with(".rpm") {
        "sudo dnf install"
    } else if name.ends_with(".pkg.tar.zst") {
        "sudo pacman -U"
    } else {
        return None;
    };
    Some(format!("{manager} ./{name}"))
}

#[cfg(test)]
mod tests {
    use super::install_command;

    #[test]
    fn each_system_package_names_its_own_install_command() {
        for (name, command) in [
            (
                "Patina-9.8.7-linux-x86_64.deb",
                "sudo apt install ./Patina-9.8.7-linux-x86_64.deb",
            ),
            (
                "Patina-9.8.7-linux-x86_64.rpm",
                "sudo dnf install ./Patina-9.8.7-linux-x86_64.rpm",
            ),
            (
                "Patina-9.8.7-linux-x86_64.pkg.tar.zst",
                "sudo pacman -U ./Patina-9.8.7-linux-x86_64.pkg.tar.zst",
            ),
        ] {
            assert_eq!(install_command(name).as_deref(), Some(command));
        }
        for name in ["Patina-9.8.7-linux-x86_64.AppImage", "Patina.tar.zst", ""] {
            assert_eq!(install_command(name), None, "{name}");
        }
    }
}
