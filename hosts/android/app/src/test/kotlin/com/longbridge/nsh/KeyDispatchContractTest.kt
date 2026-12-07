package com.longbridge.nsh

import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * Verifies the Android `KeyDispatch` -> JNI (`Native`) key event bridge carries
 * source timestamps (`eventTime`) on down and up, plus `keyCancel` and
 * `keyReset` on focus loss (#457).
 */
class KeyDispatchContractTest {
    @Test
    fun nativeKeyBridgeCarriesSourceTimestampsAndCancelReset() {
        val nativeClass = Native::class.java

        val keyDown =
            nativeClass.getDeclaredMethod(
                "keyDown",
                Long::class.javaPrimitiveType,
                Int::class.javaPrimitiveType,
                Int::class.javaPrimitiveType,
                Int::class.javaPrimitiveType,
                Int::class.javaPrimitiveType,
                Int::class.javaPrimitiveType,
                Long::class.javaPrimitiveType,
                Boolean::class.javaPrimitiveType,
                Boolean::class.javaPrimitiveType,
                Int::class.javaPrimitiveType,
                Int::class.javaPrimitiveType,
                Boolean::class.javaPrimitiveType,
                Boolean::class.javaPrimitiveType,
                Boolean::class.javaPrimitiveType,
            )
        assertEquals(Boolean::class.javaPrimitiveType, keyDown.returnType)

        val keyUp =
            nativeClass.getDeclaredMethod(
                "keyUp",
                Long::class.javaPrimitiveType,
                Int::class.javaPrimitiveType,
                Int::class.javaPrimitiveType,
                Int::class.javaPrimitiveType,
                Int::class.javaPrimitiveType,
                Int::class.javaPrimitiveType,
                Long::class.javaPrimitiveType,
                Int::class.javaPrimitiveType,
                Boolean::class.javaPrimitiveType,
                Boolean::class.javaPrimitiveType,
            )
        assertEquals(Boolean::class.javaPrimitiveType, keyUp.returnType)

        val keyCancel =
            nativeClass.getDeclaredMethod(
                "keyCancel",
                Long::class.javaPrimitiveType,
                Int::class.javaPrimitiveType,
            )
        assertEquals(Boolean::class.javaPrimitiveType, keyCancel.returnType)

        val keyReset =
            nativeClass.getDeclaredMethod(
                "keyReset",
                Long::class.javaPrimitiveType,
            )
        assertEquals(Void.TYPE, keyReset.returnType)
    }
}
