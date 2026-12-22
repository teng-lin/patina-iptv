//! Standalone simulator runner for the opt-in Settings bundle.

#[cfg(all(target_os = "ios", target_abi = "sim"))]
fn main() {
    #[cfg(feature = "screens")]
    let registry = iptv_app::mixed::screens_registry();
    #[cfg(not(feature = "screens"))]
    let registry = iptv_app::mixed::registry();
    nsh_platform_ios::set_ui_sets(vec![nsh_base::registry(), registry]);
    nsh_platform_ios::set_components(iptv_app::components);
    nsh_ios_app::main();
}

#[cfg(not(all(target_os = "ios", target_abi = "sim")))]
compile_error!("build this opt-in runner for an iOS simulator");
