package com.hantekllc.iptvrs.host

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ScannerPictureTest {
    @Test fun `the size closest to 720p is read`() {
        val offered = listOf(4000 to 3000, 1920 to 1080, 1280 to 960, 1280 to 720, 640 to 480)
        assertEquals(1280 to 720, ScannerPicture.size(offered))
        assertEquals(640 to 480, ScannerPicture.size(listOf(640 to 480)))
        assertNull(ScannerPicture.size(emptyList()))
    }

    @Test fun `the picture covers a square finder however the device is held`() {
        // A phone: its sensor is mounted a quarter turn off.
        val phone = ScannerPicture.upright(1280, 720, 90)
        assertEquals(720 to 1280, phone)
        for (degrees in listOf(0, 90, 180, 270)) {
            assertEquals(1f, ScannerPicture.cover(phone, degrees, 720, 720), 0f)
        }
        // A tablet that is naturally wide.
        assertEquals(1280 to 720, ScannerPicture.upright(1280, 720, 0))
    }

    @Test fun `a wide finder is covered across the side that needs more`() {
        val phone = ScannerPicture.upright(1280, 720, 90)
        // Held sideways the picture is 1280 wide, held upright 720.
        assertEquals(1f, ScannerPicture.cover(phone, 90, 1280, 600), 0f)
        assertEquals(2f, ScannerPicture.cover(phone, 0, 1440, 600), 0f)
    }
}
