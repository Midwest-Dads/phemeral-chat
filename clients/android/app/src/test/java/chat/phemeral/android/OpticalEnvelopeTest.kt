package chat.phemeral.android

import org.junit.Assert.*
import org.junit.Test

class OpticalEnvelopeTest {
    @Test fun losslessRoundTripIncludingNonUtf8AndZeroBytes() {
        for (size in OpticalEnvelope.MIN_FRAME_BYTES..OpticalEnvelope.MAX_FRAME_BYTES) {
            val bytes = ByteArray(size) { (it * 37).toByte() }
            val text = OpticalEnvelope.encode(bytes)
            assertTrue(text.length <= OpticalEnvelope.MAX_TEXT_CHARS)
            assertArrayEquals(bytes, OpticalEnvelope.decode(text))
        }
    }
    @Test fun rejectsWrongPrefixWhitespaceNonCanonicalAndOutOfBounds() {
        val valid = OpticalEnvelope.encode(ByteArray(71))
        for (text in listOf("", "https://example.invalid/", valid.replace("PH1:", "PH0:"),
            "$valid\n", valid.trimEnd('='), "PH1:AA==", "PH1:" + "A".repeat(300))) {
            assertThrows(IllegalArgumentException::class.java) { OpticalEnvelope.decode(text) }
        }
        assertThrows(IllegalArgumentException::class.java) { OpticalEnvelope.encode(ByteArray(199)) }
    }
}
