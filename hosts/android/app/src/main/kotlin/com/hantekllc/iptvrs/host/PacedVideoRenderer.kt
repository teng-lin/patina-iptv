package com.hantekllc.iptvrs.host

import android.os.Build
import android.os.Handler
import android.os.Looper
import androidx.annotation.OptIn
import androidx.media3.common.Format
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.DecoderReuseEvaluation
import androidx.media3.exoplayer.DecoderReuseEvaluation.DISCARD_REASON_WORKAROUND
import androidx.media3.exoplayer.DecoderReuseEvaluation.REUSE_RESULT_NO
import androidx.media3.exoplayer.mediacodec.MediaCodecAdapter
import androidx.media3.exoplayer.mediacodec.MediaCodecInfo
import androidx.media3.exoplayer.video.MediaCodecVideoRenderer

/**
 * Media3's video renderer with its frame releases paced by [FramePacing]:
 * every release target passes the [FrameGate], which is the one owner of
 * duplicate suppression (Media3's identical-time skip is off), and every
 * processed buffer's time feeds the [FrameRateMeter]. The gate resets
 * where Media3's own release state does: a position reset, the renderer
 * enabled, a new stream period, a new surface.
 *
 * In [FramePacing.stock] mode Media3 controls frame release (its own skip
 * on, the gate only in the shadow), with the counters still running.
 *
 * Patina sets no video effects: with a Media3 VideoSink (effects), the
 * releases would feed the effects graph, not the display, and the gate
 * would have to be bypassed there.
 */
@OptIn(UnstableApi::class)
internal class PacedVideoRenderer(
    builder: Builder,
    private val pacing: FramePacing,
) : MediaCodecVideoRenderer(builder) {
    override fun shouldSkipBuffersWithIdenticalReleaseTime(): Boolean = pacing.stock

    override fun canReuseCodec(
        codecInfo: MediaCodecInfo,
        oldFormat: Format,
        newFormat: Format,
        isAdaptiveFormatChange: Boolean,
    ): DecoderReuseEvaluation {
        val reuse = super.canReuseCodec(codecInfo, oldFormat, newFormat, isAdaptiveFormatChange)
        return if (reuse.result != REUSE_RESULT_NO && needsDecoderResetForResize(codecInfo.name, oldFormat, newFormat)) {
            DecoderReuseEvaluation(codecInfo.name, oldFormat, newFormat, REUSE_RESULT_NO, DISCARD_REASON_WORKAROUND)
        } else {
            reuse
        }
    }

    override fun shouldForceRenderOutputBuffer(
        earlyUs: Long,
        elapsedSinceLastRenderUs: Long,
    ): Boolean {
        val force = super.shouldForceRenderOutputBuffer(earlyUs, elapsedSinceLastRenderUs)
        if (force) pacing.markForced()
        return force
    }

    override fun renderOutputBufferV21(
        codec: MediaCodecAdapter,
        index: Int,
        presentationTimeUs: Long,
        releaseTimeNs: Long,
    ) {
        if (pacing.admit(releaseTimeNs, System.nanoTime())) {
            super.renderOutputBufferV21(codec, index, presentationTimeUs, releaseTimeNs)
            pacing.onReleased(presentationTimeUs)
        } else {
            skipOutputBuffer(codec, index, presentationTimeUs)
        }
    }

    // Before Media3's bookkeeping: with the last buffer of a stream period
    // it calls onProcessedStreamChange, which must see this buffer counted.
    override fun onProcessedOutputBuffer(presentationTimeUs: Long) {
        pacing.onProcessed(presentationTimeUs)
        super.onProcessedOutputBuffer(presentationTimeUs)
        pacing.onDroppedInputs(decoderCounters.droppedInputBufferCount.toLong())
    }

    override fun setPlaybackSpeed(
        currentPlaybackSpeed: Float,
        targetPlaybackSpeed: Float,
    ) {
        super.setPlaybackSpeed(currentPlaybackSpeed, targetPlaybackSpeed)
        pacing.onSpeed(currentPlaybackSpeed)
    }

    override fun onProcessedStreamChange() {
        super.onProcessedStreamChange()
        pacing.onStreamChange()
    }

    override fun onPositionReset(
        positionUs: Long,
        joining: Boolean,
        sampleStreamIsResetToKeyFrame: Boolean,
    ) {
        super.onPositionReset(positionUs, joining, sampleStreamIsResetToKeyFrame)
        pacing.onPositionReset()
    }

    override fun onEnabled(
        joining: Boolean,
        mayRenderStartOfStream: Boolean,
    ) {
        super.onEnabled(joining, mayRenderStartOfStream)
        pacing.onPositionReset()
    }

    override fun handleMessage(
        messageType: Int,
        message: Any?,
    ) {
        super.handleMessage(messageType, message)
        if (messageType == MSG_SET_VIDEO_OUTPUT) pacing.onOutputChanged()
    }

    override fun onCodecInitialized(
        name: String,
        configuration: MediaCodecAdapter.Configuration,
        initializedTimestampMs: Long,
        initializationDurationMs: Long,
    ) {
        super.onCodecInitialized(name, configuration, initializedTimestampMs, initializationDurationMs)
        // Media3 owns the listener when tunneling (it drives tunneled output).
        if (pacing.countPresented && Build.VERSION.SDK_INT >= 34 && !getConfiguration().tunneling) {
            val looper = Looper.myLooper() ?: return
            getCodec()?.setOnFrameRenderedListener({ _, _, renderedNs -> pacing.onPresented(renderedNs) }, Handler(looper))
        }
    }
}

// When reused for smaller video, this decoder writes into the top left of
// its old output buffer. Create a fresh codec on the same surface.
internal fun needsDecoderResetForResize(
    decoderName: String,
    oldFormat: Format,
    newFormat: Format,
): Boolean =
    decoderName == "c2.goldfish.h264.decoder" &&
        oldFormat.width > 0 &&
        oldFormat.height > 0 &&
        newFormat.width > 0 &&
        newFormat.height > 0 &&
        (newFormat.width < oldFormat.width || newFormat.height < oldFormat.height)
