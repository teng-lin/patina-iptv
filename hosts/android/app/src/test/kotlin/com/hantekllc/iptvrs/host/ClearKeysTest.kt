package com.hantekllc.iptvrs.host

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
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

    @Test fun valuesThatAreNoKeysAreLeftOut() {
        assertFalse(keys.isEmpty)
        assertTrue(ClearKeys(emptyMap()).isEmpty)
        assertTrue(ClearKeys(mapOf(id to "short", "\"" to key)).isEmpty)
    }
}
