package com.hantekllc.iptvrs.host

import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class HostBootTest {
    @Test
    fun buildConfigMatchesSelectedAndroidRendererAndPreservesStockIdentity() {
        val expectedRenderer = System.getenv("PATINA_ANDROID_RENDERER") ?: "mixed-screens"
        val expectedTsx = BuildConfig.MIXED_TSX_PILOT || expectedRenderer == "mixed-screens"
        assertEquals(expectedTsx, BuildConfig.TSX_ASSET_BUNDLE)
        if (!BuildConfig.MIXED_TSX_PILOT && System.getenv("IPTV_VALIDATION_APP_ID") == null) {
            assertEquals("com.hantekllc.iptvrs", BuildConfig.APPLICATION_ID)
        }
    }

    @Test
    fun rustRollbackLaunchesRustRootOnly() {
        val calls = mutableListOf<String>()
        val mode =
            launchHostApp(
                tsxAssetBundle = false,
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
    fun tsxHostLaunchesAssetBundleOnly() {
        val calls = mutableListOf<String>()
        val mode =
            launchHostApp(
                tsxAssetBundle = true,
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
    fun tsxHostFailsLoudlyWhenAssetBundleMissing() {
        val calls = mutableListOf<String>()
        assertThrows(IllegalStateException::class.java) {
            launchHostApp(
                tsxAssetBundle = true,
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
