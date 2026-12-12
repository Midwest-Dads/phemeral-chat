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
    @Test fun qrCodecRoundTripUsesDecodedTextNotQrCodewords() {
        val frame = ByteArray(198) { (it * 17).toByte() }
        val text = OpticalEnvelope.encode(frame)
        val matrix = com.google.zxing.qrcode.QRCodeWriter().encode(text, com.google.zxing.BarcodeFormat.QR_CODE, 512, 512)
        val source = object : com.google.zxing.LuminanceSource(matrix.width, matrix.height) {
            override fun getRow(y: Int, row: ByteArray?): ByteArray = ByteArray(width) { x -> if (matrix[x, y]) 0 else 255.toByte() }
            override fun getMatrix(): ByteArray = ByteArray(width * height) { i -> if (matrix[i % width, i / width]) 0 else 255.toByte() }
        }
        val decoded = com.google.zxing.qrcode.QRCodeReader().decode(com.google.zxing.BinaryBitmap(com.google.zxing.common.HybridBinarizer(source)))
        assertArrayEquals(frame, OpticalEnvelope.decode(decoded.text))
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
