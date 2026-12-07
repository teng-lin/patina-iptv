package com.hantekllc.iptvrs.host

import org.junit.Assert.assertEquals
import org.junit.Test

class VideoFrameTimingTest {
    @Test fun reportsReleaseAndCodecCountsInSeparateWindows() {
        val timing = VideoFrameTiming(0L)
        timing.released(10_000_000L)
        timing.released(40_000_000L)
        timing.codecRendered(-1L)
        timing.codecRendered(10_000_000L)
        assertEquals(VideoFrameTiming.Sample(50, 2, 1, 30_000, 10_000), timing.sample(50_000_000L))

        // During a stall there is no completed gap but the last release keeps aging.
        assertEquals(VideoFrameTiming.Sample(50, 0, 0, null, 60_000), timing.sample(100_000_000L))

        timing.released(120_000_000L)
        timing.codecRendered(40_000_000L)
        assertEquals(VideoFrameTiming.Sample(50, 1, 1, 80_000, 30_000), timing.sample(150_000_000L))
    }

    @Test fun disablingDiscardsThePartialWindowAndPreviousRelease() {
        val pacing = FramePacing(stock = false, countPresented = true) { 0L }
        pacing.onReleased(0L)
        assertEquals(null, pacing.timingSample())
        pacing.setTiming(true)
        pacing.onReleased(1L)
        pacing.setTiming(false)
        assertEquals(null, pacing.timingSample())
        pacing.setTiming(true)
        val sample = checkNotNull(pacing.timingSample())
        assertEquals(0L, sample.releases)
        assertEquals(null, sample.releaseAgeUs)
    }
}
