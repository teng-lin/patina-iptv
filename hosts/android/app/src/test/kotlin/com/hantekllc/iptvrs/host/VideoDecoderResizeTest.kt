package com.hantekllc.iptvrs.host

import androidx.media3.common.Format
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class VideoDecoderResizeTest {
    private val goldfish = "c2.goldfish.h264.decoder"
    private val hd =
        Format
            .Builder()
            .setWidth(1280)
            .setHeight(720)
            .build()
    private val sd =
        Format
            .Builder()
            .setWidth(640)
            .setHeight(360)
            .build()

    @Test fun shrinkingGoldfishVideoNeedsANewDecoder() {
        assertTrue(needsDecoderResetForResize(goldfish, hd, sd))
    }

    @Test fun keepsMedia3ReusePolicyOutsideTheWorkaround() {
        val unknown = Format.Builder().setWidth(640).build()

        assertFalse(needsDecoderResetForResize(goldfish, hd, hd))
        assertFalse(needsDecoderResetForResize(goldfish, sd, hd))
        assertFalse(needsDecoderResetForResize(goldfish, hd, unknown))
        assertFalse(needsDecoderResetForResize(goldfish, unknown, sd))
        assertFalse(needsDecoderResetForResize("c2.android.avc.decoder", hd, sd))
    }
}
