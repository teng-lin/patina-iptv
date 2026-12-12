package com.hantekllc.iptvrs.host

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.provider.Settings

/** Opens the notification page for the installed variant, including validation builds. */
object NotificationSettings {
    @Volatile private lateinit var app: Context

    fun attach(context: Context) {
        app = context.applicationContext
        initialize()
    }

    @JvmStatic private external fun initialize()

    @JvmStatic fun open(): Boolean {
        if (!::app.isInitialized) return false
        val intent =
            Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                .putExtra(Settings.EXTRA_APP_PACKAGE, app.packageName)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        return try {
            app.startActivity(intent)
            true
        } catch (_: ActivityNotFoundException) {
            false
        } catch (_: SecurityException) {
            false
        }
    }
}
