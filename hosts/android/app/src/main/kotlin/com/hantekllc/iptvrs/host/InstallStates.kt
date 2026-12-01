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
     * Room for the session's copy of the APK plus what installing it unpacks
     * and copies (up to about the APK again); with the APK already [staged] in
     * a kept session, only the latter.
     */
    fun spaceNeeded(
        length: Long,
        staged: Boolean = false,
    ): Long = (if (staged) 0L else length) + maxOf(64L * 1024 * 1024, length)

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

    /**
     * The confirmation closed with no answer from Android: a session that is
     * [gone] was declined (Android abandons it). One still there may be one
     * Android is installing after the viewer accepted (a slow box, a large
     * APK), so it keeps [CONFIRMING] and is checked again; so does an unknown
     * one (null).
     */
    fun afterConfirmation(gone: Boolean?): Int = if (gone == true) DECLINED else CONFIRMING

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

/**
 * The committed session whose results the panel waits for. Results for any
 * other session (an earlier attempt's, arriving late) are ignored. Not
 * thread-safe: [SessionInstaller] holds its lock around every call.
 */
internal class CommittedSession {
    var id = -1
        private set

    /** Android now holds [session]; its results decide the panel. */
    fun commit(session: Int) {
        id = session
    }

    fun answers(session: Int): Boolean = session != -1 && session == id

    /**
     * A new attempt begins: the earlier committed session no longer answers.
     * Returns it when it should be abandoned too (Android still waits on its
     * confirmation and it holds a full copy of the APK); one Android is
     * installing ([InstallStates.WAITING]) is left alone.
     */
    fun begin(state: Int): Int? {
        val earlier = id
        id = -1
        return earlier.takeIf { it != -1 && state != InstallStates.WAITING }
    }

    /** Stops waiting on it; returns it, or null when there was none. */
    fun clear(): Int? {
        val earlier = id
        id = -1
        return earlier.takeIf { it != -1 }
    }
}
