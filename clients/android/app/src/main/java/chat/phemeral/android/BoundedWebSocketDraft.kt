package chat.phemeral.android

import java.nio.ByteBuffer
import org.java_websocket.WebSocketImpl
import org.java_websocket.drafts.Draft
import org.java_websocket.drafts.Draft_6455
import org.java_websocket.enums.Opcode
import org.java_websocket.exceptions.InvalidDataException
import org.java_websocket.exceptions.InvalidHandshakeException
import org.java_websocket.extensions.IExtension
import org.java_websocket.framing.Framedata
import org.java_websocket.handshake.Handshakedata

/**
 * Bounds BEFORE library message aggregation, not merely after onMessage allocation.
 * Java-WebSocket 1.6.0's intermediate-fragment limit omission (CVE-2026-90584) is guarded here.
 * No compression extension. Every copied draft must retain these limits.
 */
internal class BoundedWebSocketDraft : Draft_6455(emptyList<IExtension>(), MAX_MESSAGE_BYTES) {
    private var messageBytes = 0L
    private var fragments = 0
    private var windowStart = System.nanoTime()
    private var events = 0

    override fun copyInstance(): Draft = BoundedWebSocketDraft()

    override fun translateHandshake(buffer: ByteBuffer): Handshakedata {
        if (buffer.remaining() > MAX_HTTP_HEADER_BYTES) throw InvalidHandshakeException("Upgrade header too large")
        return super.translateHandshake(buffer)
    }

    override fun processFrame(socket: WebSocketImpl, frame: Framedata) {
        val now = System.nanoTime()
        if (now - windowStart >= 1_000_000_000L) { windowStart = now; events = 0 }
        events++
        if (events > MAX_EVENTS_PER_SECOND) throw InvalidDataException(1008, "Frame rate exceeded")
        val opcode = frame.opcode
        if (opcode == Opcode.TEXT) throw InvalidDataException(1003, "Binary messages required")
        if (opcode == Opcode.BINARY || opcode == Opcode.CONTINUOUS) {
            val nextSize = messageBytes + frame.payloadData.remaining()
            if (nextSize > MAX_MESSAGE_BYTES || fragments + 1 > MAX_FRAGMENTS) {
                throw InvalidDataException(1009, "Message limit exceeded")
            }
            messageBytes = nextSize
            fragments++
            super.processFrame(socket, frame)
            if (frame.isFin) { messageBytes = 0; fragments = 0 }
        } else super.processFrame(socket, frame)
    }

    companion object {
        const val MAX_MESSAGE_BYTES = 1024
        const val MAX_HTTP_HEADER_BYTES = 8192
        const val MAX_FRAGMENTS = 64
        const val MAX_EVENTS_PER_SECOND = 128
    }
}
