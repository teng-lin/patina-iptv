package com.hantekllc.iptvrs.host

import android.os.Looper
import android.util.Base64
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.DrmInitData
import androidx.media3.common.Format
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.analytics.PlayerId
import androidx.media3.exoplayer.drm.DefaultDrmSessionManager
import androidx.media3.exoplayer.drm.DrmSession
import androidx.media3.exoplayer.drm.DrmSessionEventListener
import androidx.media3.exoplayer.drm.DrmSessionManager
import androidx.media3.exoplayer.drm.DrmSessionManagerProvider
import androidx.media3.exoplayer.drm.FrameworkMediaDrm
import androidx.media3.exoplayer.drm.LocalMediaDrmCallback
import androidx.media3.extractor.mp4.PsshAtomUtil
import java.math.BigInteger
import java.util.UUID

/**
 * A stream's ClearKey content keys by key id, both 32 hex digits (as the
 * Rust side normalizes them), for Android's own ClearKey system.
 */
@OptIn(UnstableApi::class)
internal class ClearKeys(
    keys: Map<String, String>,
) {
    private val keys = keys.filter { (id, key) -> HEX.matches(id) && HEX.matches(key) }

    val isEmpty get() = keys.isEmpty()

    /** The W3C ClearKey license: what a license server would answer. */
    fun license(encode: (ByteArray) -> String = ::base64Url): String =
        keys.entries.joinToString(",", "{\"keys\":[", "],\"type\":\"temporary\"}") { (id, key) ->
            "{\"kty\":\"oct\",\"kid\":\"${encode(bytes(id))}\",\"k\":\"${encode(bytes(key))}\"}"
        }

    /**
     * What opens a ClearKey session: the common `pssh` box naming these key
     * ids. Manifests made for other systems carry only those systems' boxes,
     * so the stream's own cannot be relied on. `schemeType` stays the
     * stream's (`cenc` or `cbcs`).
     */
    fun initData(schemeType: String?) =
        DrmInitData(schemeType, DrmInitData.SchemeData(C.CLEARKEY_UUID, MimeTypes.VIDEO_MP4, pssh()))

    /** The box alone. */
    fun pssh(): ByteArray = PsshAtomUtil.buildPsshAtom(C.COMMON_PSSH_UUID, keys.keys.map(::uuid).toTypedArray(), null)

    /** One session with every key, shared by the stream's tracks. */
    fun sessions(): DrmSessionManager =
        ClearKeySessions(
            this,
            DefaultDrmSessionManager
                .Builder()
                .setUuidAndExoMediaDrmProvider(C.CLEARKEY_UUID, FrameworkMediaDrm.DEFAULT_PROVIDER)
                .build(LocalMediaDrmCallback(license().toByteArray())),
        )

    private companion object {
        val HEX = Regex("[0-9a-f]{32}")

        fun bytes(hex: String) = hex.chunked(2).map { it.toInt(16).toByte() }.toByteArray()

        fun uuid(hex: String) = UUID(BigInteger(hex.take(16), 16).toLong(), BigInteger(hex.drop(16), 16).toLong())

        fun base64Url(bytes: ByteArray): String = Base64.encodeToString(bytes, Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP)
    }
}

/** Decrypts with the open stream's [keys]; without any, no DRM is supported. */
@OptIn(UnstableApi::class)
internal class ClearKeyProvider(
    private val keys: () -> ClearKeys,
) : DrmSessionManagerProvider {
    override fun get(mediaItem: MediaItem): DrmSessionManager {
        val keys = keys()
        return if (keys.isEmpty) DrmSessionManager.DRM_UNSUPPORTED else keys.sessions()
    }
}

/** [sessions] for formats of any DRM system, opened with [keys]' own init data. */
@OptIn(UnstableApi::class)
private class ClearKeySessions(
    private val keys: ClearKeys,
    private val sessions: DrmSessionManager,
) : DrmSessionManager {
    /**
     * Picture and sound get the session even when the manifest declares no
     * protection: the segments can still be encrypted, and a decoder set
     * up without one cannot take them. It passes clear samples on.
     */
    private fun keyed(format: Format): Format {
        val declared = format.drmInitData
        val media = MimeTypes.isVideo(format.sampleMimeType) || MimeTypes.isAudio(format.sampleMimeType)
        if (declared == null && !media) return format
        return format.buildUpon().setDrmInitData(keys.initData(declared?.schemeType)).build()
    }

    override fun setPlayer(
        playbackLooper: Looper,
        playerId: PlayerId,
    ) = sessions.setPlayer(playbackLooper, playerId)

    override fun prepare() = sessions.prepare()

    override fun release() = sessions.release()

    override fun preacquireSession(
        eventDispatcher: DrmSessionEventListener.EventDispatcher?,
        format: Format,
    ): DrmSessionManager.DrmSessionReference = sessions.preacquireSession(eventDispatcher, keyed(format))

    override fun acquireSession(
        eventDispatcher: DrmSessionEventListener.EventDispatcher?,
        format: Format,
    ): DrmSession? = sessions.acquireSession(eventDispatcher, keyed(format))

    override fun getCryptoType(format: Format): Int = sessions.getCryptoType(keyed(format))
}
