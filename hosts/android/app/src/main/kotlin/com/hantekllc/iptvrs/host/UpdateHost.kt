package com.hantekllc.iptvrs.host

import android.app.Activity
import android.content.Context
import java.io.File
import java.io.IOException
import java.lang.ref.WeakReference

/** What the direct APK's `PackageInstaller` session code provides. */
internal interface Installer {
    /** Once per process: abandon sessions an earlier process left behind. */
    fun cleanup(context: Context)

    /** With [staged], the APK is already in a kept session: only room to install it counts. */
    fun prepare(
        context: Context,
        length: Long,
        code: Long,
        staged: Boolean,
    ): Int

    /** A new session's id, or -1. */
    fun begin(
        context: Context,
        length: Long,
    ): Int

    fun write(
        session: Int,
        bytes: ByteArray,
    ): Boolean

    /** Flush and sync what was written. */
    fun finish(session: Int): Boolean

    fun commit(
        context: Context,
        session: Int,
    ): Boolean

    fun abandon(
        context: Context,
        session: Int,
    )

    fun openSettings(activity: Activity): Boolean

    /** One of the post-commit [InstallStates]. */
    fun state(): Int

    /** The viewer is back: show a confirmation Android asked for meanwhile. */
    fun resumed(activity: Activity)

    /** The commit's answer, from the result receiver on the main thread. */
    fun result(
        activity: Activity?,
        session: Int,
        status: Int,
        confirm: android.content.Intent?,
    )
}

/**
 * The Rust update flow's entry points. The installer exists only in the
 * directly distributed APK (`src/directRelease`); the Play build has none and
 * never holds `REQUEST_INSTALL_PACKAGES`.
 */
internal object UpdateHost {
    @Volatile private var owner = WeakReference<Activity>(null)

    @Volatile private var installer: Installer? = null

    @Volatile private var application: Context? = null

    @JvmStatic private external fun initialize()

    fun attach(activity: Activity) {
        if (BuildConfig.BUILD_TYPE != "directRelease") return
        initialize()
        application = activity.applicationContext
        val found =
            installer ?: runCatching {
                Class
                    .forName("com.hantekllc.iptvrs.host.SessionInstaller")
                    .getDeclaredConstructor()
                    .newInstance() as Installer
            }.getOrNull()
        installer = found
        try {
            found?.cleanup(activity.applicationContext)
        } catch (_: RuntimeException) {
            // A launch must never fail on the previous attempt's leftovers.
        }
        // The handoff before PackageInstaller sessions staged APKs here.
        val cache = activity.cacheDir
        Thread {
            cache.listFiles()?.filter { owns(cache, it) }?.forEach { it.delete() }
            activity.applicationContext
                .getSharedPreferences("pending-app-update", Context.MODE_PRIVATE)
                .edit()
                .clear()
                .apply()
        }.start()
    }

    fun resumed(activity: Activity) {
        if (BuildConfig.BUILD_TYPE != "directRelease") return
        owner = WeakReference(activity)
        installer?.resumed(activity)
    }

    fun paused(activity: Activity) {
        if (owner.get() === activity) owner = WeakReference(null)
    }

    /** The legacy handoff's staged file: `patina-update-*.apk` in the cache. */
    internal fun owns(
        cache: File,
        path: File,
    ): Boolean {
        if (!path.name.startsWith("patina-update-") ||
            !path.name.endsWith(".apk") ||
            path.parentFile != cache
        ) {
            return false
        }
        // Android may alias /data/user/0 to /data/data. Resolve the cache itself,
        // while requiring the final entry to retain its name under that root.
        return try {
            path.canonicalFile == File(cache.canonicalFile, path.name)
        } catch (_: IOException) {
            false
        }
    }

    private fun foreground(): Activity? = owner.get()?.takeUnless { it.isFinishing || it.isDestroyed }

    // The application context, not the activity: the permission dialog keeps
    // checking while Android's settings screen has paused Patina.
    @JvmStatic fun prepare(
        length: Long,
        code: Long,
        staged: Boolean,
    ): Int {
        val context = application ?: return InstallStates.NO_INSTALLER
        val installer = installer ?: return InstallStates.NO_INSTALLER
        return try {
            installer.prepare(context, length, code, staged)
        } catch (_: RuntimeException) {
            InstallStates.NO_INSTALLER
        }
    }

    @JvmStatic fun begin(length: Long): Int {
        val context = application ?: return -1
        return try {
            installer?.begin(context, length) ?: -1
        } catch (_: RuntimeException) {
            -1
        } catch (_: IOException) {
            -1
        }
    }

    @JvmStatic fun write(
        session: Int,
        bytes: ByteArray,
    ): Boolean = installer?.write(session, bytes) ?: false

    @JvmStatic fun finish(session: Int): Boolean = installer?.finish(session) ?: false

    // Android's confirmation opens now, or when Patina is next in front.
    // [InstallStates.COMMITTED], [InstallStates.COMMIT_RECORDING] (the
    // session is kept for later) or [InstallStates.COMMIT_FAILED].
    @JvmStatic fun commit(session: Int): Int {
        val context = application ?: return InstallStates.COMMIT_FAILED
        if (RecordingHost.updateMustWait()) return InstallStates.COMMIT_RECORDING
        return if (installer?.commit(context, session) == true) {
            InstallStates.COMMITTED
        } else {
            InstallStates.COMMIT_FAILED
        }
    }

    @JvmStatic fun abandon(session: Int) {
        val context = application ?: return
        installer?.abandon(context, session)
    }

    /** From the result receiver; a process started only for it has no installer. */
    fun result(
        session: Int,
        status: Int,
        confirm: android.content.Intent?,
    ) {
        installer?.result(foreground(), session, status, confirm)
    }

    @JvmStatic fun openSettings(): Boolean {
        val activity = foreground() ?: return false
        return installer?.openSettings(activity) ?: false
    }

    @JvmStatic fun installState(): Int = installer?.state() ?: InstallStates.IDLE
}
