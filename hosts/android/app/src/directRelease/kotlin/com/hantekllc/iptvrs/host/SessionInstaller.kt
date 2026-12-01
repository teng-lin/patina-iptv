package com.hantekllc.iptvrs.host

import android.app.Activity
import android.app.PendingIntent
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.storage.StorageManager
import java.io.IOException
import java.io.OutputStream

/**
 * Installs a verified update through a `PackageInstaller` session. Rust streams
 * the download into [write] while it hashes it, and commits only when the
 * length and SHA-256 match the signed manifest; anything else abandons it.
 * Android itself refuses another package (`setAppPackageName`), another
 * signer, or a downgrade. Loaded by name from [UpdateHost]; direct APK only.
 */
internal class SessionInstaller : Installer {
    private val main = Handler(Looper.getMainLooper())

    /** Sessions this process created; any other one of ours is stale. */
    private val created = mutableSetOf<Int>()
    private var cleaned = false
    private var current = -1
    private var session: PackageInstaller.Session? = null
    private var stream: OutputStream? = null

    @Volatile private var state = InstallStates.IDLE

    /** The session whose result the panel waits for; others' are stale. */
    private val committed = CommittedSession()

    @Volatile private var confirmation: Intent? = null

    /** The confirmation was shown; Android may never answer a Back press. */
    @Volatile private var confirming = false

    /** For abandoning a committed session from the result's thread. */
    @Volatile private var appContext: Context? = null

    @Synchronized override fun cleanup(context: Context) {
        if (cleaned) return
        cleaned = true
        val installer = context.packageManager.packageInstaller
        val sessions =
            try {
                installer.mySessions
            } catch (_: RuntimeException) {
                return
            }
        for (info in sessions) {
            if (info.sessionId in created) continue
            // Runs at every launch: a session in an odd state must not stop
            // Patina from starting.
            try {
                installer.abandonSession(info.sessionId)
            } catch (_: RuntimeException) {
            }
        }
    }

    override fun prepare(
        context: Context,
        length: Long,
        code: Long,
        staged: Boolean,
    ): Int {
        val manager = context.packageManager

        @Suppress("DEPRECATION")
        val info = manager.getPackageInfo(context.packageName, 0)
        val installed = if (Build.VERSION.SDK_INT >= 28) info.longVersionCode else info.versionCode.toLong()
        return InstallStates.prepared(
            recording = RecordingHost.updateMustWait(),
            installer = systemInstaller(manager) != null,
            permitted = manager.canRequestPackageInstalls(),
            length = length,
            staged = staged,
            code = code,
            installed = installed,
        ) {
            try {
                val storage = context.getSystemService(StorageManager::class.java)
                storage.getAllocatableBytes(storage.getUuidForPath(context.filesDir))
            } catch (_: IOException) {
                0L
            }
        }
    }

    @Synchronized override fun begin(
        context: Context,
        length: Long,
    ): Int {
        if (current != -1) abandon(context, current)
        // An earlier attempt's session that Android still waits on (its
        // confirmation left unanswered) holds a full copy of the APK: a new
        // attempt replaces it. One Android is installing is left alone.
        // Either way the earlier session no longer answers: its late results
        // (a confirmation in the middle of this download) are ignored.
        committed.begin(state)?.let { abandonSession(context, it) }
        val installer = context.packageManager.packageInstaller
        val params =
            PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
                setAppPackageName(context.packageName)
                setSize(length)
                setInstallReason(PackageManager.INSTALL_REASON_USER)
                if (Build.VERSION.SDK_INT >= 31) {
                    // The first in-app update always asks; silent ones are out of scope.
                    setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_REQUIRED)
                }
                if (Build.VERSION.SDK_INT >= 34) {
                    setPackageSource(PackageInstaller.PACKAGE_SOURCE_DOWNLOADED_FILE)
                }
            }
        val id = installer.createSession(params)
        created += id
        // Current from the start: a failure below abandons it through the
        // open session, which it also closes.
        current = id
        try {
            val opened = installer.openSession(id)
            session = opened
            stream = opened.openWrite("base.apk", 0, length)
        } catch (error: IOException) {
            abandon(context, id)
            throw error
        } catch (error: RuntimeException) {
            abandon(context, id)
            throw error
        }
        state = InstallStates.IDLE
        confirmation = null
        confirming = false
        return id
    }

    @Synchronized override fun write(
        session: Int,
        bytes: ByteArray,
    ): Boolean {
        if (session != current) return false
        return try {
            stream?.write(bytes) != null
        } catch (_: IOException) {
            false
        } catch (_: RuntimeException) {
            false
        }
    }

    @Synchronized override fun finish(session: Int): Boolean {
        if (session != current) return false
        val out = stream ?: return false
        return try {
            this.session?.fsync(out)
            out.close()
            stream = null
            true
        } catch (_: IOException) {
            false
        } catch (_: RuntimeException) {
            false
        }
    }

    @Synchronized override fun commit(
        context: Context,
        session: Int,
    ): Boolean {
        val open = this.session
        if (session != current || stream != null || open == null) return false
        appContext = context.applicationContext
        val result = Intent(context, InstallResultReceiver::class.java).setPackage(context.packageName)
        // The installer adds the status and confirmation extras: mutable, and
        // explicit (required for a mutable PendingIntent from API 34).
        val flags =
            PendingIntent.FLAG_UPDATE_CURRENT or
                if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
        return try {
            committed.commit(session)
            state = InstallStates.WAITING
            open.commit(PendingIntent.getBroadcast(context, session, result, flags).intentSender)
            open.close()
            this.session = null
            current = -1
            true
        } catch (_: RuntimeException) {
            state = InstallStates.IDLE
            abandon(context, session)
            false
        }
    }

    @Synchronized override fun abandon(
        context: Context,
        session: Int,
    ) {
        if (session == current) {
            try {
                stream?.close()
            } catch (_: IOException) {
            }
            stream = null
            this.session?.let {
                try {
                    it.abandon()
                } catch (_: RuntimeException) {
                }
            }
            this.session = null
            current = -1
        } else {
            try {
                context.packageManager.packageInstaller.abandonSession(session)
            } catch (_: RuntimeException) {
            }
        }
        created -= session
    }

    override fun openSettings(activity: Activity): Boolean {
        for ((action, own) in InstallStates.permissionScreens) {
            val intent = Intent(action)
            if (own) intent.data = Uri.fromParts("package", activity.packageName, null)
            try {
                activity.startActivity(intent)
                return true
            } catch (_: ActivityNotFoundException) {
            } catch (_: SecurityException) {
            }
        }
        return false
    }

    override fun state(): Int = state

    /** Bumped by every [resumed]: only the latest check of a confirmation runs. */
    private var watch = 0

    @Synchronized override fun resumed(activity: Activity) {
        confirmation?.let { return show(activity, it) }
        if (!confirming || state != InstallStates.CONFIRMING) return
        // Some Android versions never report a confirmation left with Back,
        // and the installer also closes once the viewer accepts, while
        // Android is still installing. Declined, Android abandons the
        // session; accepted, it stays until the result arrives. So check the
        // session every few seconds and call it declined only once it is gone
        // with no result. Closing the panel stops waiting; a new attempt
        // replaces a session the viewer left unanswered.
        val session = committed.id
        val installer = activity.applicationContext.packageManager.packageInstaller
        val token = ++watch
        lateinit var check: Runnable
        check =
            Runnable {
                synchronized(this) {
                    val current = token == watch && confirming && state == InstallStates.CONFIRMING
                    if (!current || !committed.answers(session)) return@Runnable
                    val gone =
                        try {
                            installer.getSessionInfo(session) == null
                        } catch (_: RuntimeException) {
                            null
                        }
                    if (InstallStates.afterConfirmation(gone) == InstallStates.DECLINED) {
                        confirming = false
                        committed.clear()
                        state = InstallStates.DECLINED
                    } else {
                        main.postDelayed(check, CONFIRMATION_CHECK_MS)
                    }
                }
            }
        main.postDelayed(check, CONFIRMATION_CHECK_MS)
    }

    @Synchronized override fun result(
        activity: Activity?,
        session: Int,
        status: Int,
        confirm: Intent?,
    ) {
        // A late answer for an earlier attempt must not decide this one.
        if (!committed.answers(session)) return
        val next = InstallStates.fromStatus(status)
        if (next != InstallStates.CONFIRMING) {
            confirmation = null
            confirming = false
            state = next
            return
        }
        if (confirm == null) {
            state = InstallStates.UNAVAILABLE
            abandonCommitted(activity ?: appContext)
            return
        }
        state = InstallStates.CONFIRMING
        confirmation = confirm
        if (activity != null) show(activity, confirm)
    }

    /** Opens Android's own confirmation, and only a system installer's. */
    @Synchronized private fun show(
        activity: Activity,
        confirm: Intent,
    ) {
        confirmation = null
        val target = confirm.resolveActivityInfo(activity.packageManager, 0)
        if (target == null ||
            target.applicationInfo.flags and ApplicationInfo.FLAG_SYSTEM == 0
        ) {
            state = InstallStates.UNAVAILABLE
            abandonCommitted(activity)
            return
        }
        try {
            activity.startActivity(confirm.setClassName(target.packageName, target.name))
            confirming = true
        } catch (_: RuntimeException) {
            state = InstallStates.UNAVAILABLE
            abandonCommitted(activity)
        }
    }

    /**
     * Abandons the committed session that can no longer be confirmed, so its
     * copy of the APK does not stay until the next launch. Its late results
     * no longer match [committed] and are ignored.
     */
    @Synchronized private fun abandonCommitted(context: Context?) {
        val session = committed.clear() ?: return
        confirmation = null
        confirming = false
        if (context != null) abandonSession(context, session)
    }

    private fun abandonSession(
        context: Context,
        session: Int,
    ) {
        try {
            context.packageManager.packageInstaller.abandonSession(session)
        } catch (_: RuntimeException) {
        }
        created -= session
    }

    private companion object {
        const val CONFIRMATION_CHECK_MS = 3_000L
    }

    /** The OS package installer; some boxes strip it. */
    private fun systemInstaller(manager: PackageManager) =
        manager
            .queryIntentActivities(
                Intent(Intent.ACTION_INSTALL_PACKAGE)
                    .setDataAndType(Uri.parse("content://update/base.apk"), "application/vnd.android.package-archive"),
                PackageManager.MATCH_SYSTEM_ONLY or PackageManager.MATCH_DEFAULT_ONLY,
            ).firstOrNull {
                it.activityInfo.applicationInfo.flags and ApplicationInfo.FLAG_SYSTEM != 0 &&
                    manager.checkPermission(
                        android.Manifest.permission.INSTALL_PACKAGES,
                        it.activityInfo.packageName,
                    ) == PackageManager.PERMISSION_GRANTED
            }
}
