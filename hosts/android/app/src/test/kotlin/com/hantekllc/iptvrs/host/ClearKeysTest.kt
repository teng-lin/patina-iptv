package com.hantekllc.iptvrs.host

import android.os.Looper
import androidx.media3.common.C
import androidx.media3.common.DrmInitData
import androidx.media3.common.Format
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.exoplayer.analytics.PlayerId
import androidx.media3.exoplayer.drm.DrmSession
import androidx.media3.exoplayer.drm.DrmSessionEventListener
import androidx.media3.exoplayer.drm.DrmSessionManager
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.Base64

class ClearKeysTest {
    // An id whose halves both have their top bit set.
    private val id = "ff112233445566778899aabbccddeeff"
    private val key = "0f1e2d3c4b5a69788796a5b4c3d2e1f0"
    private val keys = ClearKeys(mapOf(id to key))

    private val encode = { bytes: ByteArray -> Base64.getUrlEncoder().withoutPadding().encodeToString(bytes) }

    private fun hex(value: String) = Base64.getUrlDecoder().decode(value).joinToString("") { "%02x".format(it) }

    @Test fun theLicenseHoldsEveryKeyAsTheW3cFormatHasIt() {
        val second = "0".repeat(32)
        val license = JSONObject(ClearKeys(linkedMapOf(id to key, second to id)).license(encode))
        assertEquals("temporary", license.getString("type"))
        val held = license.getJSONArray("keys")
        val pairs = (0 until held.length()).map { held.getJSONObject(it) }
        assertTrue(pairs.all { it.getString("kty") == "oct" })
        assertEquals(listOf(id to key, second to id), pairs.map { hex(it.getString("kid")) to hex(it.getString("k")) })
    }

    @Test fun theSessionOpensWithTheKeyIdsInACommonBox() {
        // Size, "pssh", version 1, the common system's id, one key id, no data.
        val box = "00000034" + "70737368" + "01000000" + "1077efecc0b24d02ace33c1e52e2fb4b" + "00000001" + id + "00000000"
        assertEquals(box, keys.pssh().joinToString("") { "%02x".format(it) })
    }

    /** Records the format each call was given. */
    private class Asked : DrmSessionManager {
        val formats = mutableListOf<Format>()

        override fun setPlayer(
            playbackLooper: Looper,
            playerId: PlayerId,
        ) = Unit

        override fun preacquireSession(
            eventDispatcher: DrmSessionEventListener.EventDispatcher?,
            format: Format,
        ): DrmSessionManager.DrmSessionReference {
            formats += format
            return DrmSessionManager.DrmSessionReference.EMPTY
        }

        override fun acquireSession(
            eventDispatcher: DrmSessionEventListener.EventDispatcher?,
            format: Format,
        ): DrmSession? {
            formats += format
            return null
        }

        override fun getCryptoType(format: Format): Int {
            formats += format
            return C.CRYPTO_TYPE_FRAMEWORK
        }
    }

    /** What the sessions are asked for with [format], the same by every way in. */
    private fun asked(format: Format): DrmInitData? {
        val asked = Asked()
        val sessions = ClearKeySessions(keys, asked)
        sessions.preacquireSession(null, format)
        sessions.acquireSession(null, format)
        sessions.getCryptoType(format)
        assertEquals(3, asked.formats.size)
        return asked.formats
            .map { it.drmInitData }
            .distinct()
            .single()
    }

    private fun format(mimeType: String) = Format.Builder().setSampleMimeType(mimeType)

    @Test fun pictureAndSoundAreOpenedWithThePlaylistsKeysWhateverTheManifestDeclares() {
        val widevine = DrmInitData("cenc", DrmInitData.SchemeData(C.WIDEVINE_UUID, MimeTypes.VIDEO_MP4, byteArrayOf(1)))
        for (type in listOf(MimeTypes.VIDEO_H264, MimeTypes.AUDIO_AAC)) {
            assertEquals(keys.initData(null), asked(format(type).build()))
            assertEquals(keys.initData("cenc"), asked(format(type).setDrmInitData(widevine).build()))
        }
        assertEquals(C.CLEARKEY_UUID, keys.initData("cenc").get(0).uuid)
    }

    @Test fun undeclaredTextAndImagesNeedNoSession() {
        for (type in listOf(MimeTypes.TEXT_VTT, MimeTypes.IMAGE_JPEG)) assertNull(asked(format(type).build()))
    }

    @Test fun aStreamWithoutKeysHasNoDrm() {
        val provider = ClearKeyProvider { ClearKeys(emptyMap()) }
        assertSame(DrmSessionManager.DRM_UNSUPPORTED, provider.get(MediaItem.EMPTY))
    }

    @Test fun valuesThatAreNoKeysAreLeftOut() {
        assertFalse(keys.isEmpty)
        assertTrue(ClearKeys(emptyMap()).isEmpty)
        assertTrue(ClearKeys(mapOf(id to "short", "\"" to key)).isEmpty)
    }
}
