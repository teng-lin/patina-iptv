package com.hantekllc.iptvrs.host

import android.view.Display
import androidx.annotation.OptIn
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.DecoderCounters
import androidx.media3.exoplayer.ExoPlayer
import java.util.concurrent.atomic.AtomicLong

/** Samples an open Media3 playback attempt on the existing main-thread ticker. */
@OptIn(UnstableApi::class)
internal class PlaybackDiagnostics(
    private val pacing: FramePacing,
) {
    private companion object {
        val nextEntry = AtomicLong()
    }

    private var enabled = false
    private var entry = 0L
    private var hasVideo = false
    private var lastCounters: DecoderCounters? = null
    private var lastDecoderInits = 0
    private var decoderGeneration = 0L

    fun setEnabled(
        enabled: Boolean,
        playWhenReady: Boolean,
    ) {
        this.enabled = enabled
        setPlayingIntent(playWhenReady)
    }

    fun setPlayingIntent(playWhenReady: Boolean) {
        pacing.setTiming(enabled && entry != 0L && playWhenReady)
    }

    fun open(playWhenReady: Boolean): Long {
        entry = nextEntry.incrementAndGet()
        hasVideo = false
        setPlayingIntent(playWhenReady)
        pacing.resetTiming()
        return entry
    }

    fun firstFrame(openedEntry: Long) {
        if (openedEntry == entry && !hasVideo) {
            hasVideo = true
            pacing.resetTiming()
        }
    }

    fun close() {
        entry = 0L
        hasVideo = false
        lastCounters = null
        pacing.setTiming(false)
    }

    fun sample(
        player: ExoPlayer,
        display: () -> Display?,
    ): Map<String, Any?>? {
        if (!enabled || entry == 0L) return null
        val buffering = player.playbackState == Player.STATE_BUFFERING
        if (!buffering && player.playbackState != Player.STATE_READY) return null
        val format = if (hasVideo) player.videoFormat else null
        val counters = if (format != null) player.videoDecoderCounters?.also { it.ensureUpdated() } else null
        val timing = if (format != null) pacing.timingSample() else null
        val decoderInits = counters?.decoderInitCount ?: 0
        if (counters !== lastCounters || decoderInits != lastDecoderInits) {
            lastCounters = counters
            lastDecoderInits = decoderInits
            decoderGeneration++
        }
        return mapOf(
            "entry" to entry,
            "buffering" to buffering,
            "paused" to !player.playWhenReady,
            "width" to format?.width?.takeIf { it > 0 },
            "height" to format?.height?.takeIf { it > 0 },
            "declared_fps" to format?.frameRate?.takeIf { it.isFinite() && it > 0 },
            "speed" to format?.let { pacing.playbackSpeed() },
            "buffer_ms" to player.totalBufferedDuration,
            "display_hz" to display()?.mode?.refreshRate?.takeIf { it.isFinite() && it > 0 },
            "decoder_generation" to counters?.let { decoderGeneration },
            "dropped_buffers" to counters?.droppedBufferCount,
            "dropped_inputs" to counters?.droppedInputBufferCount,
            "window_ms" to timing?.windowMs,
            "releases" to timing?.releases,
            "codec_rendered" to timing?.codecRendered?.takeIf { pacing.countPresented },
            "max_release_gap_us" to timing?.maxReleaseGapUs,
            "release_age_us" to timing?.releaseAgeUs,
        )
    }
}
