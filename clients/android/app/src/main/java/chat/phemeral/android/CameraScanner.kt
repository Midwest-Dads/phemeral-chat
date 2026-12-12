package chat.phemeral.android

import android.annotation.SuppressLint
import android.util.Size
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.ReaderException
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/** Only compose after runtime CAMERA permission succeeds. Nothing is recorded or persisted. */
@SuppressLint("MissingPermission")
@Composable
internal fun CameraScanner(modifier: Modifier, ticket: ScanTicket, onFrame: (ByteArray) -> Unit, onUnavailable: () -> Unit) {
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current
    val preview = remember(context) { PreviewView(context).apply { implementationMode = PreviewView.ImplementationMode.COMPATIBLE } }
    AndroidView(factory = { preview }, modifier = modifier)
    // Immutable callbacks captured per exact scanner/client lifetime, never latest-state indirection.
    DisposableEffect(preview, lifecycle, ticket) {
        val executor = Executors.newSingleThreadExecutor()
        val main = ContextCompat.getMainExecutor(context)
        val active = AtomicBoolean(true)
        val deliveryPending = AtomicBoolean(false) // At most one optical callback queued on the UI executor.
        val providerFuture = ProcessCameraProvider.getInstance(context)
        var provider: ProcessCameraProvider? = null
        var analysis: ImageAnalysis? = null
        var cameraPreview: Preview? = null
        providerFuture.addListener({
            if (active.get()) {
                try {
                    provider = providerFuture.get()
                    val previewUseCase = Preview.Builder().build().also { it.surfaceProvider = preview.surfaceProvider }
                    val analyzer = ImageAnalysis.Builder()
                        .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                        .setResolutionSelector(ResolutionSelector.Builder().setResolutionStrategy(
                            ResolutionStrategy(Size(640, 480), ResolutionStrategy.FALLBACK_RULE_CLOSEST_LOWER_THEN_HIGHER)
                        ).build()).build()
                    cameraPreview = previewUseCase
                    analysis = analyzer
                    val reader = QRCodeReader()
                    var lastAnalysis = 0L
                    analyzer.setAnalyzer(executor) { image ->
                        var luminance: ByteArray? = null
                        try {
                            val now = android.os.SystemClock.elapsedRealtime()
                            if (active.get() && !deliveryPending.get() && now - lastAnalysis >= 120) {
                                lastAnalysis = now
                                luminance = copyLuminance(image)
                                val source = PlanarYUVLuminanceSource(luminance, image.width, image.height,
                                    0, 0, image.width, image.height, false)
                                val result = reader.decode(BinaryBitmap(HybridBinarizer(source)),
                                    mapOf(DecodeHintType.CHARACTER_SET to "US-ASCII"))
                                val frame = OpticalEnvelope.decode(result.text)
                                if (deliveryPending.compareAndSet(false, true)) {
                                    try {
                                        main.execute {
                                            try { if (active.get()) onFrame(frame) else frame.fill(0) }
                                            finally { deliveryPending.set(false) }
                                        }
                                    } catch (_: Exception) { frame.fill(0); deliveryPending.set(false) }
                                } else frame.fill(0)
                            }
                        } catch (_: ReaderException) {
                            // Ordinary camera frame with no decodable QR. Never log raw result/image.
                        } catch (_: IllegalArgumentException) {
                            // Wrong app, oversize or malformed optical envelope; do not invoke FFI.
                        } finally {
                            luminance?.fill(0)
                            reader.reset()
                            image.close()
                        }
                    }
                    provider?.bindToLifecycle(lifecycle, CameraSelector.DEFAULT_BACK_CAMERA, previewUseCase, analyzer)
                } catch (_: Exception) { if (active.get()) onUnavailable() }
            }
        }, main)
        onDispose {
            active.set(false)
            analysis?.clearAnalyzer()
            val ownedUseCases = listOfNotNull(analysis, cameraPreview).toTypedArray()
            if (ownedUseCases.isNotEmpty()) provider?.unbind(*ownedUseCases)
            executor.shutdown()
        }
    }
}

private fun copyLuminance(image: ImageProxy): ByteArray {
    val width = image.width
    val height = image.height
    require(width > 0 && height > 0 && width.toLong() * height <= 1920L * 1080) { "Camera frame too large" }
    val plane = image.planes[0]
    val buffer = plane.buffer.duplicate()
    val start = buffer.position()
    val last = start.toLong() + (height - 1).toLong() * plane.rowStride + (width - 1).toLong() * plane.pixelStride
    require(plane.rowStride > 0 && plane.pixelStride > 0 && last < buffer.limit()) { "Invalid camera buffer" }
    return ByteArray(width * height).also { bytes ->
        for (row in 0 until height) for (column in 0 until width) {
            bytes[row * width + column] = buffer.get(start + row * plane.rowStride + column * plane.pixelStride)
        }
    }
}
