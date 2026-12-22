package com.hantekllc.iptvrs.host

/** Which NSH runtime entry [TvActivity] launches after registering host components. */
internal enum class HostBootMode {
    RUST_ROOT,
    MIXED_TSX_ASSET_BUNDLE,
}

internal fun selectHostBootMode(tsxAssetBundle: Boolean): HostBootMode =
    if (tsxAssetBundle) HostBootMode.MIXED_TSX_ASSET_BUNDLE else HostBootMode.RUST_ROOT

internal fun launchHostApp(
    tsxAssetBundle: Boolean,
    runRustApp: (String) -> Unit,
    loadAssetBundle: (String) -> Boolean,
): HostBootMode {
    val mode = selectHostBootMode(tsxAssetBundle)
    when (mode) {
        HostBootMode.RUST_ROOT -> runRustApp("nsh")
        HostBootMode.MIXED_TSX_ASSET_BUNDLE -> {
            check(loadAssetBundle("nsh")) {
                "Android TSX host failed to load assets/nsh/bundle.nshc"
            }
        }
    }
    return mode
}
