package com.hantekllc.iptvrs.host

import android.content.pm.PackageInstaller
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class InstallStatesTest {
    private val apk = 87L * 1024 * 1024

    private fun prepared(
        recording: Boolean = false,
        installer: Boolean = true,
        permitted: Boolean = true,
        allocatable: Long = 10L * apk,
        code: Long = 1_000_116,
        installed: Long = 1_000_115,
    ) = InstallStates.prepared(recording, installer, permitted, apk, code, installed) { allocatable }

    @Test fun aDownloadStartsOnlyWhenEverythingIsInPlace() {
        assertEquals(InstallStates.READY, prepared())
        assertEquals(InstallStates.RECORDING, prepared(recording = true, permitted = false))
        assertEquals(InstallStates.NO_INSTALLER, prepared(installer = false, permitted = false))
        assertEquals(InstallStates.NOT_NEWER, prepared(code = 1_000_115))
        assertEquals(InstallStates.NOT_NEWER, prepared(code = 1_000_114, permitted = false))
        assertEquals(InstallStates.NEEDS_PERMISSION, prepared(permitted = false, allocatable = 0))
        assertEquals(InstallStates.NO_SPACE, prepared(allocatable = apk))
    }

    @Test fun storageIsQueriedOnlyOnceEverythingElseAllowsADownload() {
        var queries = 0
        val state = { permitted: Boolean ->
            InstallStates.prepared(false, true, permitted, apk, 1_000_116, 1_000_115) {
                queries++
                10L * apk
            }
        }
        assertEquals(InstallStates.NEEDS_PERMISSION, state(false))
        assertEquals(0, queries)
        assertEquals(InstallStates.READY, state(true))
        assertEquals(1, queries)
    }

    @Test fun theSessionNeedsOneApkOfSpacePlusAMargin() {
        // Streaming into the session: one copy, not a cached file and a copy.
        val needed = InstallStates.spaceNeeded(apk)
        assertTrue(needed < 2 * apk)
        assertEquals(apk + 64L * 1024 * 1024, needed)
        assertEquals(InstallStates.READY, prepared(allocatable = needed))
        assertEquals(InstallStates.NO_SPACE, prepared(allocatable = needed - 1))
        assertEquals(600L * 1024 * 1024, InstallStates.spaceNeeded(400L * 1024 * 1024))
    }

    @Test fun aKeptDownloadNeedsOnlyRoomToInstallIt() {
        // The APK is already in the kept session: its space is not counted twice.
        val staged = InstallStates.spaceNeeded(apk, staged = true)
        assertEquals(64L * 1024 * 1024, staged)
        val state = { allocatable: Long ->
            InstallStates.prepared(false, true, true, apk, 1_000_116, 1_000_115, staged = true) { allocatable }
        }
        assertEquals(InstallStates.READY, state(staged))
        assertEquals(InstallStates.NO_SPACE, state(staged - 1))
    }

    @Test fun everyInstallerStatusHasAPlainState() {
        val cases =
            mapOf(
                PackageInstaller.STATUS_PENDING_USER_ACTION to InstallStates.CONFIRMING,
                PackageInstaller.STATUS_SUCCESS to InstallStates.SUCCESS,
                PackageInstaller.STATUS_FAILURE_ABORTED to InstallStates.DECLINED,
                PackageInstaller.STATUS_FAILURE_BLOCKED to InstallStates.BLOCKED,
                PackageInstaller.STATUS_FAILURE_STORAGE to InstallStates.STORAGE,
                PackageInstaller.STATUS_FAILURE_CONFLICT to InstallStates.REFUSED,
                PackageInstaller.STATUS_FAILURE_INCOMPATIBLE to InstallStates.REFUSED,
                PackageInstaller.STATUS_FAILURE_INVALID to InstallStates.REFUSED,
                PackageInstaller.STATUS_FAILURE to InstallStates.FAILED,
                PackageInstaller.STATUS_FAILURE_TIMEOUT to InstallStates.FAILED,
                12345 to InstallStates.FAILED,
            )
        for ((status, state) in cases) assertEquals("status $status", state, InstallStates.fromStatus(status))
    }

    @Test fun thePanelWaitsOnlyWhileAndroidHasNotAnswered() {
        assertFalse(InstallStates.settled(InstallStates.WAITING))
        assertFalse(InstallStates.settled(InstallStates.CONFIRMING))
        for (state in listOf(
            InstallStates.SUCCESS,
            InstallStates.DECLINED,
            InstallStates.REFUSED,
            InstallStates.STORAGE,
            InstallStates.BLOCKED,
            InstallStates.FAILED,
            InstallStates.UNAVAILABLE,
        )) {
            assertTrue("state $state", InstallStates.settled(state))
        }
    }

    @Test fun permissionScreensGoFromPatinasOwnEntryToSecuritySettings() {
        assertEquals(
            listOf(
                "android.settings.MANAGE_UNKNOWN_APP_SOURCES" to true,
                "android.settings.MANAGE_UNKNOWN_APP_SOURCES" to false,
                "android.settings.SECURITY_SETTINGS" to false,
            ),
            InstallStates.permissionScreens,
        )
    }
}
