//! The update channel is fixed by the builder. The OS identity and Patina
//! profile stay unchanged when NSH switches the UI package.
use super::platform;
use std::fs::File;

#[cfg(target_os = "linux")]
type Exit = platform::gtk4::glib::ExitCode;
#[cfg(any(target_os = "macos", windows))]
type Exit = std::process::ExitCode;

const ID: &str = env!("PATINA_UI_ID");
const CONFIG: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ui-updater.json"));

pub(super) fn run_app(source: platform::AppSource, mut options: platform::AppOptions) -> Exit {
    let platform::AppSource::Bundle(bundle) = source else {
        return platform::run_app(source, options);
    };
    // A second process must never interpret another process's live trial
    // as a failed startup. Keep the lock through engine shutdown.
    let Some(support) = nsh_engine::support_dir() else {
        return platform::run_app(platform::AppSource::Bundle(bundle), options);
    };
    let directory = nsh_engine::updates::updates_dir(&support, ID);
    let Ok(_lease) = lock(&directory) else {
        return platform::run_app(platform::AppSource::Bundle(bundle), options);
    };
    let shipped = super::restrict_plugin(bundle.with_app_id(Some(ID)));
    let selected =
        iptv_app::ui_updates::select(shipped, CONFIG, &support, iptv_app::mixed::root_mounted);
    if let Some(assets) = selected.assets {
        options.asset_base = Some(platform::AssetBase::Directory(assets));
    }
    platform::run_app(platform::AppSource::Bundle(selected.bundle), options)
}

fn lock(directory: &std::path::Path) -> std::io::Result<File> {
    std::fs::create_dir_all(directory)?;
    let file = File::options()
        .create(true)
        .append(true)
        .open(directory.join("patina.lock"))?;
    file.try_lock()?;
    Ok(file)
}
