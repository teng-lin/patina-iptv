package com.hantekllc.iptvrs.host

import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class HostBootTest {
    @Test
    fun defaultBuildLaunchesRustRootOnly() {
        val calls = mutableListOf<String>()
        val mode =
            launchHostApp(
                mixedPilot = false,
                runRustApp = { dir -> calls += "rust:$dir" },
                loadAssetBundle = { dir ->
                    calls += "tsx:$dir"
                    true
                },
            )
        assertEquals(HostBootMode.RUST_ROOT, mode)
        assertEquals(listOf("rust:nsh"), calls)
    }

    @Test
    fun optInMixedPilotLaunchesAssetBundleOnly() {
        val calls = mutableListOf<String>()
        val mode =
            launchHostApp(
                mixedPilot = true,
                runRustApp = { dir -> calls += "rust:$dir" },
                loadAssetBundle = { dir ->
                    calls += "tsx:$dir"
                    true
                },
            )
        assertEquals(HostBootMode.MIXED_TSX_ASSET_BUNDLE, mode)
        assertEquals(listOf("tsx:nsh"), calls)
    }

    @Test
    fun mixedPilotFailsLoudlyWhenAssetBundleMissing() {
        val calls = mutableListOf<String>()
        assertThrows(IllegalStateException::class.java) {
            launchHostApp(
                mixedPilot = true,
                runRustApp = { dir -> calls += "rust:$dir" },
                loadAssetBundle = { dir ->
                    calls += "tsx:$dir"
                    false
                },
            )
        }
        assertEquals(listOf("tsx:nsh"), calls)
    }
}
