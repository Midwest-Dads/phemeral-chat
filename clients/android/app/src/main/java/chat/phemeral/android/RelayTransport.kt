package chat.phemeral.android

import java.net.URI
import java.nio.ByteBuffer
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import javax.net.ssl.SSLParameters
import org.java_websocket.WebSocket
import org.java_websocket.WebSocketImpl
import org.java_websocket.client.WebSocketClient
import org.java_websocket.framing.Framedata
import org.java_websocket.handshake.ServerHandshake

/** Socket I/O only. All auth, readiness, padding and application wire bytes belong to Rust. */
internal class RelayTransport(
    endpoint: URI,
    private val listener: Listener,
) : AutoCloseable {
    interface Listener {
        fun opened()
        /** False means the bounded consumer queue is full: close rather than buffer more. */
        fun binary(bytes: ByteArray): Boolean
        fun closed()
    }
    private val stopped = AtomicBoolean(false)
    private val sendLock = Any()
    private val lifecycleLock = Any()
    private val deadlines = Executors.newSingleThreadScheduledExecutor()
    private val socket: WebSocketClient = object : WebSocketClient(endpoint, BoundedWebSocketDraft(), null, 10_000) {
        override fun onOpen(handshake: ServerHandshake) {
            if (!stopped.get()) listener.opened() else terminate()
        }
        override fun onMessage(text: String) { terminate() }
        override fun onMessage(bytes: ByteBuffer) {
            if (stopped.get()) return
            if (bytes.remaining() !in 1..BoundedWebSocketDraft.MAX_MESSAGE_BYTES) { terminate(); return }
            val owned = ByteArray(bytes.remaining()).also { bytes.get(it) }
            if (!listener.binary(owned)) { owned.fill(0); terminate() }
        }
        override fun onClose(code: Int, reason: String, remote: Boolean) { notifyClosed() }
        override fun onError(exception: Exception) { terminate() }
        override fun onSetSSLParameters(parameters: SSLParameters) {
            super.onSetSSLParameters(parameters) // Includes HTTPS hostname validation; never replace it.
            parameters.protocols = parameters.protocols.filter { it == "TLSv1.3" || it == "TLSv1.2" }.toTypedArray()
            check(parameters.protocols.isNotEmpty()) { "Modern TLS unavailable" }
        }
        override fun onWebsocketPing(connection: WebSocket, frame: Framedata) {
            synchronized(sendLock) {
                if (!queueAvailable()) { terminate(); return }
                super.onWebsocketPing(connection, frame)
            }
        }
    }.apply {
        connectionLostTimeout = 15
        setSocketFactory(TlsPolicy.socketFactory())
    }

    fun connect(): Unit = synchronized(lifecycleLock) {
        if (stopped.get()) return@synchronized
        try {
            deadlines.schedule({ if (!socket.isOpen) terminate() }, 10, TimeUnit.SECONDS)
            // Includes library-generated pings, not only application sends/pong responses.
            deadlines.scheduleWithFixedDelay({ if (!queueAvailable()) terminate() }, 1, 1, TimeUnit.SECONDS)
            socket.connect()
        } catch (_: Exception) { terminate() }
    }

    fun send(bytes: ByteArray): Boolean = synchronized(sendLock) {
        if (stopped.get() || !socket.isOpen || bytes.size !in 1..BoundedWebSocketDraft.MAX_MESSAGE_BYTES || !queueAvailable()) {
            terminate()
            false
        } else try {
            socket.send(bytes)
            true // Queued only. NOT a delivery receipt and never grounds for refund/resend.
        } catch (_: Exception) { terminate(); false }
    }

    private fun queueAvailable(): Boolean = (socket.connection as? WebSocketImpl)?.outQueue?.size?.let { it < 16 } ?: false

    private fun notifyClosed() {
        if (stopped.compareAndSet(false, true)) {
            deadlines.shutdownNow()
            listener.closed()
        }
    }

    private fun terminate(): Unit = synchronized(lifecycleLock) {
        notifyClosed()
        // Also interrupts blocked connect/TLS/write work; never join a network thread on the UI thread.
        try { socket.socket?.close() } catch (_: Exception) { /* Already closed. */ }
        try { socket.closeConnection(1001, "") } catch (_: Exception) { /* Never log server reasons or exceptions. */ }
    }

    override fun close(): Unit = terminate()
}
