package com.hantekllc.iptvrs.host

/** Which NSH runtime entry [TvActivity] launches after registering host components. */
internal enum class HostBootMode {
    RUST_ROOT,
    MIXED_TSX_ASSET_BUNDLE,
}

internal fun selectHostBootMode(mixedPilot: Boolean): HostBootMode =
    if (mixedPilot) HostBootMode.MIXED_TSX_ASSET_BUNDLE else HostBootMode.RUST_ROOT

internal fun launchHostApp(
    mixedPilot: Boolean,
    runRustApp: (String) -> Unit,
    loadAssetBundle: (String) -> Boolean,
): HostBootMode {
    val mode = selectHostBootMode(mixedPilot)
    when (mode) {
        HostBootMode.RUST_ROOT -> runRustApp("nsh")
        HostBootMode.MIXED_TSX_ASSET_BUNDLE -> {
            check(loadAssetBundle("nsh")) {
                "Mixed TSX pilot failed to load assets/nsh/bundle.nshc"
            }
        }
    }
    return mode
}
