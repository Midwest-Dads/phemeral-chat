package chat.phemeral.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ChatNavigationTest {
    @Test fun recordingExceptionIsLimitedToDemoChatScreens() {
        for (page in Page.entries) {
            assertEquals(page == Page.HOME || page == Page.CHAT, page.demoCaptureAllowed("0.0.5", false))
            assertFalse(page.demoCaptureAllowed("0.0.5", true))
            for (version in listOf("0.0.3", "0.0.4", "0.0.6", "0.0.50")) {
                assertFalse(page.demoCaptureAllowed(version, false))
            }
        }
    }

    private val paired = ClientUiState(initialized = true, foreground = true, phase = "confirmed",
        peerReady = true, busy = false, remaining = 1uL)

    @Test fun titlesFollowNativeRenameAndResetWithoutExposingBackgroundNames() {
        assertTrue(chatTitle("", true) == "Peer")
        for (resolved in listOf("a", "b", "a")) {
            assertTrue(chatTitle(resolved, true) == resolved)
            assertTrue(chatTitle(resolved, false) == "Peer")
        }
    }

    @Test fun routesRespectAuthorityAndPrivacy() {
        assertEquals(Page.CHAT, paired.page(Page.CHAT))
        for (phase in listOf("unpaired", "display_offer", "display_reply", "deleted")) {
            assertEquals(Page.HOME, paired.copy(phase = phase).page(Page.CHAT))
        }
        val code = paired.copy(frames = listOf(byteArrayOf()))
        assertEquals(Page.CODE, code.page(Page.CHAT))
        assertEquals(Page.SCAN, code.copy(scanner = true).page(Page.CHAT))
        assertEquals(Page.STATUS, code.copy(foreground = false).page(Page.CHAT))
        assertEquals(Page.STATUS, code.copy(fatal = true).page(Page.CODE))
    }

    @Test fun onlyOriginalDisplayerCanReplenishAfterConfirmation() {
        assertTrue(paired.copy(phase = "unpaired").canStartExchange)
        assertFalse(paired.canStartExchange)
        assertTrue(paired.copy(needsPeerConfirmation = false).canStartExchange)
        assertFalse(paired.copy(needsPeerConfirmation = false, role = 1).canStartExchange)
        assertTrue(validAllocation(399, 1))
        assertFalse(validAllocation(399, 2))
        assertFalse(validAllocation(0, 5))
    }

    @Test fun sendRequiresLiveCapacityAndFitsUtf8() {
        assertTrue(paired.canSend("é".repeat(63)))
        assertFalse(paired.canSend("é".repeat(64)))
        assertFalse(paired.canSend(""))
        for (state in listOf(paired.copy(remaining = 0uL), paired.copy(peerReady = false),
            paired.copy(foreground = false), paired.copy(busy = true), paired.copy(scanner = true))) {
            assertFalse(state.canSend("x"))
        }
    }
    @Test fun equalNamesDoNotMergeTranscriptsOrUnreadState() {
        val first = paired.receive(listOf("a"), true)
        val second = paired.receive(List(110) { "b" }, false)
        assertFalse(first.unread)
        assertTrue(second.unread)
        assertEquals(100, second.messages.size)
        assertTrue(second.messages.all { it.text == "b" })
        assertTrue(first.messages.single().text == "a")
        assertFalse(paired.copy(foreground = false).receive(listOf("a"), false).unread)
        assertEquals(Page.PAIR, paired.copy(phase = "display_offer").initialPage())
        assertEquals(Page.CHAT, paired.initialPage())
        val rows = Directory(rows = mapOf("1234567" to null, "1234568" to null))
        assertFalse(rows.label("1234567") == rows.label("1234568"))
    }
    @Test fun backgroundClearsEveryTranscriptAndOpticalDisplay() {
        val sessions = listOf(paired.receive(listOf("one"), true), paired.receive(listOf("two"), false))
        sessions.forEach { before ->
            val hidden = before.copy(peerName = "b", scanner = true,
                frames = listOf(byteArrayOf(1))).hidden()
            assertTrue(hidden.messages.isEmpty() && hidden.frames.isEmpty())
            assertFalse(hidden.foreground || hidden.scanner || hidden.peerReady || hidden.unread)
            assertTrue(hidden.peerName == "Peer")
            assertTrue(hidden.privacyEpoch > before.privacyEpoch)
            assertEquals(before.remaining, hidden.remaining)
            assertTrue(hidden.receive(listOf("late"), false).messages.isEmpty())
        }
    }
}
