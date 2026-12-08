package com.hantekllc.iptvrs.host

import android.net.wifi.WifiManager
import android.view.View
import com.longbridge.nsh.NshComponent
import com.longbridge.nsh.NshComponentContext

/**
 * Lets the app hear multicast on Wi-Fi while the Share or Import screen is
 * open (`tv.nearby`, `qr_scan.rs`): Android drops it otherwise to save power,
 * and devices then never find each other.
 */
internal class NearbyComponent(
    context: NshComponentContext,
) : NshComponent {
    companion object {
        const val NAME = "tv.nearby"
    }

    private val lock =
        context.context.applicationContext
            .getSystemService(WifiManager::class.java)
            ?.createMulticastLock("patina:library-sharing")
            ?.apply { setReferenceCounted(false) }

    private val holder =
        object : View(context.context) {
            override fun onAttachedToWindow() {
                super.onAttachedToWindow()
                lock?.acquire()
            }

            override fun onDetachedFromWindow() {
                release()
                super.onDetachedFromWindow()
            }
        }.apply {
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            isFocusable = false
        }

    override fun view(): View = holder

    override fun setProp(
        name: String,
        value: Any?,
    ) = Unit

    override fun destroy() = release()

    private fun release() {
        if (lock?.isHeld == true) lock.release()
    }
}
