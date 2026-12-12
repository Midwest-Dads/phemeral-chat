package chat.phemeral.android

import android.graphics.Bitmap
import android.graphics.Color
import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.qrcode.QRCodeWriter
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel

internal object QrBitmap {
    fun render(text: String): Bitmap {
        require(text.length <= OpticalEnvelope.MAX_TEXT_CHARS && text.startsWith(OpticalEnvelope.PREFIX))
        val matrix = QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, 512, 512,
            mapOf(EncodeHintType.ERROR_CORRECTION to ErrorCorrectionLevel.M, EncodeHintType.MARGIN to 4))
        val pixels = IntArray(matrix.width * matrix.height) { position ->
            if (matrix[position % matrix.width, position / matrix.width]) Color.BLACK else Color.WHITE
        }
        return Bitmap.createBitmap(pixels, matrix.width, matrix.height, Bitmap.Config.ARGB_8888)
    }
}
