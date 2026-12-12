package chat.phemeral.android

import org.junit.Assert.*
import org.junit.Test
import javax.crypto.KeyGenerator

class MarkerCodecTest {
    private fun key() = KeyGenerator.getInstance("AES").apply { init(256) }.generateKey()

    @Test fun roundTripAndAdvance() {
        val key = key()
        val original = MarkerCodec.fresh().next()
        val restored = MarkerCodec.decrypt(MarkerCodec.encrypt(original, key), key)
        assertArrayEquals(original.id, restored.id)
        assertEquals(1L, restored.checks)
    }

    @Test fun encryptionUsesFreshNonces() {
        val key = key()
        val marker = MarkerCodec.fresh()
        assertFalse(MarkerCodec.encrypt(marker, key).contentEquals(MarkerCodec.encrypt(marker, key)))
    }

    @Test fun everyModifiedByteIsRejected() {
        val key = key()
        val bytes = MarkerCodec.encrypt(MarkerCodec.fresh(), key)
        for (index in bytes.indices) {
            val modified = bytes.copyOf()
            modified[index] = (modified[index].toInt() xor 1).toByte()
            assertThrows(Exception::class.java) { MarkerCodec.decrypt(modified, key) }
        }
    }

    @Test fun wrongKeyTruncationAndExtensionFail() {
        val key = key()
        val bytes = MarkerCodec.encrypt(MarkerCodec.fresh(), key)
        assertThrows(Exception::class.java) { MarkerCodec.decrypt(bytes, key()) }
        assertThrows(Exception::class.java) { MarkerCodec.decrypt(bytes.copyOf(bytes.size - 1), key) }
        assertThrows(Exception::class.java) { MarkerCodec.decrypt(bytes + byteArrayOf(0), key) }
    }

    @Test fun invalidCountersNeverWrap() {
        assertThrows(IllegalStateException::class.java) { StorageMarker(ByteArray(16), Long.MAX_VALUE).next() }
        assertThrows(IllegalArgumentException::class.java) { MarkerCodec.encrypt(StorageMarker(ByteArray(16), -1), key()) }
    }
}
