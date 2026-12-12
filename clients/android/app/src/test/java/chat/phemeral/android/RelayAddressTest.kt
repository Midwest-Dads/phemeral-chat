package chat.phemeral.android

import org.junit.Assert.*
import org.junit.Test

class RelayAddressTest {
    @Test fun requiresCanonicalSecureVersionedEndpoint() {
        val address = RelayAddress.parse("wss://test.invalid:9443/v0/ws", testMode = true)
        assertEquals("wss://test.invalid:9443", address.origin)
        assertEquals("/v0/ws", address.endpoint.path)
        for (invalid in listOf("ws://127.0.0.1/v0/ws", "https://test.invalid/v0/ws", "wss://u:p@test.invalid/v0/ws",
            "wss://test.invalid/v0/ws?q=x", "wss://test.invalid/v0/ws#x", "wss://TEST.invalid/v0/ws",
            "wss://test.invalid:443/v0/ws", "wss://test.invalid./v0/ws", "wss://test.invalid/v1/ws")) {
            assertThrows(Exception::class.java) { RelayAddress.parse(invalid, true) }
        }
    }
    @Test fun developmentCannotUseKnownProductionService() {
        assertThrows(IllegalArgumentException::class.java) { RelayAddress.parse("wss://relay.phemeralchat.com/v0/ws", true) }
        assertEquals("wss://relay.phemeralchat.com", RelayAddress.parse("wss://relay.phemeralchat.com/v0/ws", false).origin)
    }
}
