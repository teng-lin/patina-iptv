package com.hantekllc.iptvrs.host

/** One opt-in release trace, accessed under [FramePacing]'s lock. Times use System.nanoTime(). */
internal class VideoFrameTiming(
    private val startedNs: Long,
) {
    data class Sample(
        val windowMs: Long,
        val releases: Long,
        val codecRendered: Long,
        val maxReleaseGapUs: Long?,
        val releaseAgeUs: Long?,
    )

    private var sinceNs = startedNs
    private var releases = 0L
    private var codecRendered = 0L
    private var lastReleaseNs: Long? = null
    private var maxReleaseGapNs: Long? = null

    fun released(nowNs: Long) {
        lastReleaseNs?.let { maxReleaseGapNs = maxOf(maxReleaseGapNs ?: 0L, nowNs - it) }
        lastReleaseNs = nowNs
        releases++
    }

    fun codecRendered(renderedNs: Long) {
        // A callback for a frame rendered before this trace can arrive after a reset.
        if (renderedNs - startedNs >= 0) codecRendered++
    }

    fun sample(nowNs: Long): Sample {
        val sample =
            Sample(
                (nowNs - sinceNs) / 1_000_000,
                releases,
                codecRendered,
                maxReleaseGapNs?.div(1_000),
                lastReleaseNs?.let { (nowNs - it) / 1_000 },
            )
        sinceNs = nowNs
        releases = 0
        codecRendered = 0
        maxReleaseGapNs = null
        return sample
    }
}
