package chat.phemeral.android

import java.lang.reflect.Proxy
import java.nio.ByteBuffer
import org.java_websocket.WebSocketImpl
import org.java_websocket.WebSocketListener
import org.java_websocket.enums.Role
import org.java_websocket.exceptions.InvalidDataException
import org.java_websocket.exceptions.InvalidHandshakeException
import org.java_websocket.framing.BinaryFrame
import org.java_websocket.framing.ContinuousFrame
import org.java_websocket.framing.Framedata
import org.java_websocket.framing.TextFrame
import org.junit.Assert.*
import org.junit.Test

class BoundedWebSocketDraftTest {
    private fun socket(received: (ByteBuffer) -> Unit = {}): WebSocketImpl {
        val listener = Proxy.newProxyInstance(WebSocketListener::class.java.classLoader,
            arrayOf(WebSocketListener::class.java)) { _, method, args ->
            if (method.name == "onWebsocketMessage" && args?.get(1) is ByteBuffer) received(args[1] as ByteBuffer)
            null
        } as WebSocketListener
        return WebSocketImpl(listener, BoundedWebSocketDraft())
    }
    private fun binary(bytes: Int, final: Boolean): BinaryFrame = BinaryFrame().apply {
        setFin(final)
        setPayload(ByteBuffer.wrap(ByteArray(bytes)))
    }
    private fun continuation(bytes: Int, final: Boolean): ContinuousFrame = ContinuousFrame().apply {
        setFin(final)
        setPayload(ByteBuffer.wrap(ByteArray(bytes)))
    }

    @Test fun rejectsIntermediateFragmentAccumulationBeforeLibraryAggregation() {
        val draft = BoundedWebSocketDraft()
        val socket = socket()
        draft.processFrame(socket, binary(3000, false))
        assertThrows(InvalidDataException::class.java) { draft.processFrame(socket, continuation(1097, false)) }
    }
    @Test fun rejectsUnlimitedEmptyFragments() {
        val draft = BoundedWebSocketDraft()
        val socket = socket()
        draft.processFrame(socket, binary(0, false))
        repeat(BoundedWebSocketDraft.MAX_FRAGMENTS - 1) { draft.processFrame(socket, continuation(0, false)) }
        assertThrows(InvalidDataException::class.java) { draft.processFrame(socket, continuation(0, false)) }
    }
    @Test fun acceptsBoundedFragmentedBinaryAndResetsCounter() {
        var length = 0
        val socket = socket { length = it.remaining() }
        val draft = BoundedWebSocketDraft()
        draft.processFrame(socket, binary(3000, false))
        draft.processFrame(socket, continuation(1096, true))
        assertEquals(4096, length)
        draft.processFrame(socket, binary(4096, true))
        assertEquals(4096, length)
    }
    @Test fun rejectsOversizedDeclaredFrameBeforePayloadAllocation() {
        val draft = BoundedWebSocketDraft().apply { setParseMode(Role.CLIENT) }
        assertThrows(InvalidDataException::class.java) {
            draft.translateFrame(ByteBuffer.wrap(byteArrayOf(0x82.toByte(), 126, 0x10, 0x01)))
        }
    }
    @Test fun rejectsTextAndLargeUpgradeHeadersAndCopiesLimits() {
        val draft = BoundedWebSocketDraft()
        assertTrue(draft.copyInstance() is BoundedWebSocketDraft)
        assertEquals(4096, (draft.copyInstance() as BoundedWebSocketDraft).maxFrameSize)
        assertThrows(InvalidDataException::class.java) { draft.processFrame(socket(), TextFrame()) }
        assertThrows(InvalidHandshakeException::class.java) { draft.translateHandshake(ByteBuffer.allocate(8193)) }
    }
}
