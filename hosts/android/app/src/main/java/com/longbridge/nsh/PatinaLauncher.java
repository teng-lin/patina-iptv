package com.longbridge.nsh;

/** Access the package-private overload used by NSH's AppActivity. */
public final class PatinaLauncher {
    private PatinaLauncher() {}

    public static boolean load(NshView view, String directory) {
        return view.loadAssetBundle(directory, true);
    }
}
