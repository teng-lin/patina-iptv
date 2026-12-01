package com.hantekllc.iptvrs.host

import android.content.pm.PackageInstaller

/**
 * The states the Rust update panel shows, as plain integers shared with
 * `crates/iptv-app/src/host/updates/android.rs`. Pure, so the JVM unit tests
 * cover every decision without a device.
 */
internal object InstallStates {
    // Before a download: may it start?
    const val READY = 0
    const val RECORDING = 1
    const val NO_INSTALLER = 2
    const val NEEDS_PERMISSION = 3
    const val NO_SPACE = 4
    const val NOT_NEWER = 5

    // After the commit: what did Android answer?
    const val IDLE = 10
    const val WAITING = 11
    const val CONFIRMING = 12
    const val SUCCESS = 13
    const val DECLINED = 14
    const val REFUSED = 15
    const val STORAGE = 16
    const val BLOCKED = 17
    const val FAILED = 18

    /** Android asked for confirmation but no system installer can show it. */
    const val UNAVAILABLE = 19

    // The commit: handed to Android, or not.
    const val COMMITTED = 0
    const val COMMIT_FAILED = 1

    /** A recording started meanwhile: the session is kept, not committed. */
    const val COMMIT_RECORDING = 2

    /**
     * Room for the session's copy of the APK plus what installing it unpacks;
     * with the APK already [staged] in a kept session, only the latter.
     */
    fun spaceNeeded(
        length: Long,
        staged: Boolean = false,
    ): Long = (if (staged) 0L else length) + maxOf(64L * 1024 * 1024, length / 2)

    fun prepared(
        recording: Boolean,
        installer: Boolean,
        permitted: Boolean,
        length: Long,
        code: Long,
        installed: Long,
        staged: Boolean = false,
        // Queried last: the permission dialog polls this while it waits.
        allocatable: () -> Long,
    ): Int =
        when {
            recording -> RECORDING
            !installer -> NO_INSTALLER
            code <= installed -> NOT_NEWER
            !permitted -> NEEDS_PERMISSION
            allocatable() < spaceNeeded(length, staged) -> NO_SPACE
            else -> READY
        }

    /** A `PackageInstaller.EXTRA_STATUS` from the commit's result. */
    fun fromStatus(status: Int): Int =
        when (status) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> CONFIRMING
            PackageInstaller.STATUS_SUCCESS -> SUCCESS
            PackageInstaller.STATUS_FAILURE_ABORTED -> DECLINED
            PackageInstaller.STATUS_FAILURE_BLOCKED -> BLOCKED
            PackageInstaller.STATUS_FAILURE_STORAGE -> STORAGE
            // Another signer, another package, a downgrade or a damaged APK.
            PackageInstaller.STATUS_FAILURE_CONFLICT,
            PackageInstaller.STATUS_FAILURE_INCOMPATIBLE,
            PackageInstaller.STATUS_FAILURE_INVALID,
            -> REFUSED
            else -> FAILED
        }

    /** Whether the panel stops waiting: anything but waiting or confirming. */
    fun settled(state: Int): Boolean = state != WAITING && state != CONFIRMING

    /**
     * The screens that can grant "install unknown apps", most specific first:
     * Patina's own entry, the list of apps, then security settings (Android
     * TV builds and Fire OS that lack the first two).
     */
    val permissionScreens: List<Pair<String, Boolean>> =
        listOf(
            "android.settings.MANAGE_UNKNOWN_APP_SOURCES" to true,
            "android.settings.MANAGE_UNKNOWN_APP_SOURCES" to false,
            "android.settings.SECURITY_SETTINGS" to false,
        )
}
