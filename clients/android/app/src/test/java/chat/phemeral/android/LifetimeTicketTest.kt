package chat.phemeral.android

import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import org.junit.Assert.*
import org.junit.Test

class LifetimeTicketTest {
    private data class Owner(val value: Int)

    @Test fun equalValuesNeverSubstituteForTheExactOwner() {
        val owner = Owner(7)
        val replacement = Owner(7)
        assertEquals(owner, replacement)
        val ticket = LifetimeTicket(4, owner)
        assertTrue(ticket.matches(4, owner, true))
        assertFalse(ticket.matches(4, replacement, true))
        assertFalse(ticket.matches(4, null, true))
    }
    @Test fun queuedCallbacksCannotCrossPauseResetOrClientReplacement() {
        val owner = Owner(1)
        val old = LifetimeTicket(3, owner)
        assertFalse(old.matches(3, owner, false))
        assertFalse(old.matches(4, owner, true)) // A resume/reset cannot revive an old callback.
        assertFalse(old.matches(3, Owner(1), true)) // Even if a per-client counter happens to match.
        assertTrue(LifetimeTicket(4, owner).matches(4, owner, true))
    }
    @Test fun inFlightNativeResultIsNotPublishedAfterBackgroundAndResume() {
        val owner = Owner(2)
        val epoch = AtomicLong(1)
        val visible = AtomicBoolean(true)
        val ticket = LifetimeTicket(epoch.get(), owner)
        val started = CountDownLatch(1)
        val finish = CountDownLatch(1)
        val worker = Executors.newSingleThreadExecutor()
        try {
            val displayed = worker.submit<Boolean> {
                assertTrue(ticket.matches(epoch.get(), owner, visible.get()))
                started.countDown()
                check(finish.await(10, TimeUnit.SECONDS)) // Simulated native/storage operation.
                ticket.matches(epoch.get(), owner, visible.get()) // Mandatory post-operation check.
            }
            assertTrue(started.await(10, TimeUnit.SECONDS))
            visible.set(false)
            epoch.incrementAndGet()
            visible.set(true)
            finish.countDown()
            assertFalse(displayed.get(10, TimeUnit.SECONDS))
        } finally { finish.countDown(); worker.shutdownNow() }
    }
    @Test fun switchingBackCannotRevivePreviousActionsAtAnEqualNetworkGeneration() {
        val a = Owner(1)
        val b = Owner(1)
        val queued = LifetimeTicket(7, a)
        assertFalse(queued.matches(7, b, true))
        assertFalse(queued.matches(7, a, false))
        assertFalse(queued.matches(9, a, true))
        assertTrue(LifetimeTicket(9, a).matches(9, a, true))
    }
}
