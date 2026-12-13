package chat.phemeral.android

import org.junit.Assert.*
import org.junit.Test

class MailRefreshTest {
    @Test fun oneFetchAcrossOpenPullAndReconnect() {
        val gate = MailRefresh()
        assertTrue(gate.begin(10))
        assertFalse(gate.begin(20))
        assertTrue(gate.request())
        assertFalse(gate.request())
        assertFalse(gate.expired(30_009))
        assertTrue(gate.expired(30_010))
        gate.finish()
        assertFalse(gate.active)
        assertTrue(gate.begin(31_000))
        gate.disconnect()
        assertFalse(gate.begin(32_000))
        gate.connect()
        assertTrue(gate.begin(33_000))
    }
    @Test fun onlyPullAtTopAndKeepDraftLifetime() {
        val chat = ClientUiState(mailbox = true, foreground = true, needsPeerConfirmation = false,
            messages = listOf(ChatLine("fixture", true)), privacyEpoch = 42)
        assertFalse(chat.canPull(olderAbove = true))
        assertTrue(chat.canPull(olderAbove = false))
        val active = chat.copy(refreshing = true)
        assertFalse(active.canPull(false))
        val failed = active.copy(refreshing = false, notice = REFRESH_FAILED)
        assertEquals(chat.messages, failed.messages)
        assertEquals(chat.privacyEpoch, failed.privacyEpoch)
        assertFalse(active.hidden().refreshing)
        assertFalse(chat.copy(disconnected = true).canPull(false))
    }
}
