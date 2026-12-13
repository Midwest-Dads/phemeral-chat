package chat.phemeral.android

import java.io.File
import java.io.IOException
import java.nio.file.StandardCopyOption
import java.security.MessageDigest
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class DurableStateFileTest {
    @get:Rule val temporary = TemporaryFolder()
    private class Keys : StateKeys {
        var key: SecretKey? = null
        override fun exists() = key != null
        override fun create(): SecretKey = KeyGenerator.getInstance("AES").apply { init(256) }.generateKey().also { key = it }
        override fun existing() = checkNotNull(key)
    }
    private class Files : DurableFileOps {
        var failAt = ""
        override fun writeAndSync(pending: File, bytes: ByteArray) {
            if (failAt == "write") throw IOException("injected")
            super.writeAndSync(pending, bytes)
            if (failAt == "after-write") throw IOException("injected")
        }
        override fun replace(pending: File, state: File) {
            if (failAt == "rename") throw IOException("injected")
            java.nio.file.Files.move(pending.toPath(), state.toPath(), StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
            if (failAt == "after-rename") throw IOException("injected")
        }
        override fun syncDirectory(directory: File) {
            if (failAt == "directory-sync") throw IOException("injected")
            // Android directory fsync is not exercised here; real-device qualification is still required.
        }
    }

    private fun DurableStateFile.commit(bytes: ByteArray) =
        commit(MessageDigest.getInstance("SHA-256").digest(load()), bytes)

    @Test fun compareAndSwapSerializesTwoHandlesSharingOneAdapter() {
        val directory = File(temporary.root, "shared")
        val keys = Keys()
        val files = Files()
        val pool = Executors.newFixedThreadPool(2)
        val ready = CountDownLatch(2)
        val go = CountDownLatch(1)
        try {
            DurableStateFile.open(directory, keys, files, true).use { store ->
                store.commit(byteArrayOf(1))
                val expected = MessageDigest.getInstance("SHA-256").digest(byteArrayOf(1))
                val futures = listOf(2, 3).map { value -> pool.submit<Boolean> {
                    ready.countDown()
                    check(go.await(5, TimeUnit.SECONDS))
                    try { store.commit(expected, byteArrayOf(value.toByte())); true } catch (_: IllegalStateException) { false }
                } }
                assertTrue(ready.await(5, TimeUnit.SECONDS))
                go.countDown()
                assertEquals(1, futures.count { it.get(5, TimeUnit.SECONDS) })
                // A mismatched CAS poisons the shared adapter too; no stale handle can keep using it.
                assertThrows(IllegalStateException::class.java) { store.load() }
            }
            DurableStateFile.open(directory, keys, files, false).use { store ->
                assertTrue(store.load().single().toInt() in listOf(2, 3))
            }
        } finally { go.countDown(); pool.shutdownNow() }
    }

    @Test fun explicitCreateCommitAndResume() {
        val directory = File(temporary.root, "state")
        val keys = Keys()
        val files = Files()
        DurableStateFile.open(directory, keys, files, create = true).use { store ->
            assertTrue(store.newlyCreated)
            assertEquals(directory.canonicalPath, String(store.identity(), Charsets.UTF_8))
            assertTrue(store.identity().size in 1..4096)
            assertArrayEquals(byteArrayOf(), store.load())
            store.commit(byteArrayOf(1, 2, 3))
            assertArrayEquals(byteArrayOf(1, 2, 3), store.load())
        }
        DurableStateFile.open(directory, keys, files, create = false).use { store ->
            assertFalse(store.newlyCreated)
            assertEquals(directory.canonicalPath, String(store.identity(), Charsets.UTF_8))
            assertArrayEquals(byteArrayOf(1, 2, 3), store.load())
        }
    }

    @Test fun lifetimeLockPreventsSecondClient() {
        val directory = File(temporary.root, "state")
        val keys = Keys()
        val files = Files()
        DurableStateFile.open(directory, keys, files, true).use { store ->
            store.commit(byteArrayOf(1))
            assertThrows(Exception::class.java) { DurableStateFile.open(directory, keys, files, false) }
            assertArrayEquals(byteArrayOf(1), store.load())
        }
    }

    @Test fun ambiguousAndFailedCommitsPoisonUntilReopen() {
        for (stage in listOf("write", "after-write", "rename", "after-rename", "directory-sync")) {
            val directory = File(temporary.root, stage)
            val keys = Keys()
            val files = Files()
            DurableStateFile.open(directory, keys, files, true).use { store ->
                store.commit(byteArrayOf(1))
                files.failAt = stage
                assertThrows(IOException::class.java) { store.commit(byteArrayOf(2)) }
                files.failAt = ""
                assertThrows(IllegalStateException::class.java) { store.load() }
                assertThrows(IllegalStateException::class.java) { store.commit(byteArrayOf(3)) }
            }
            DurableStateFile.open(directory, keys, files, false).use { store ->
                val expected = if (stage in listOf("after-rename", "directory-sync")) 2 else 1
                assertArrayEquals(byteArrayOf(expected.toByte()), store.load())
            }
        }
    }

    @Test fun partialInitializationAndMissingKeysNeverReset() {
        val files = Files()
        val keys = Keys()
        val directory = File(temporary.root, "partial")
        assertTrue(directory.mkdir())
        assertThrows(IllegalStateException::class.java) { DurableStateFile.open(directory, keys, files, true) }
        assertThrows(IllegalStateException::class.java) { DurableStateFile.open(directory, keys, files, false) }
        val other = File(temporary.root, "other")
        DurableStateFile.open(other, keys, files, true).use { it.commit(byteArrayOf(1)) }
        keys.key = null
        assertThrows(IllegalStateException::class.java) { DurableStateFile.open(other, keys, files, false) }
        assertThrows(IllegalStateException::class.java) { DurableStateFile.open(other, keys, files, true) }
    }

    @Test fun emptyInitializedSentinelCannotBeResumedOrReset() {
        val directory = File(temporary.root, "state")
        val keys = Keys()
        val files = Files()
        DurableStateFile.open(directory, keys, files, true).close()
        assertThrows(IllegalStateException::class.java) { DurableStateFile.open(directory, keys, files, false) }
    }

    @Test fun tamperingAndOversizedFileFailClosed() {
        for (oversized in listOf(false, true)) {
            val directory = File(temporary.root, "tamper-$oversized")
            val keys = Keys()
            val files = Files()
            DurableStateFile.open(directory, keys, files, true).use { it.commit(byteArrayOf(1)) }
            val state = File(directory, "state")
            if (oversized) java.io.RandomAccessFile(state, "rw").use { it.setLength(EncryptedStateCodec.MAX_ENCODED_BYTES.toLong() + 1) }
            else state.writeBytes(state.readBytes().apply { this[lastIndex] = (this[lastIndex].toInt() xor 1).toByte() })
            assertThrows(Exception::class.java) { DurableStateFile.open(directory, keys, files, false) }
        }
    }

    @Test fun storageCipherIsRandomizedAndAuthenticated() {
        val key = Keys().create()
        val bytes = "synthetic opaque snapshot".toByteArray()
        val one = EncryptedStateCodec.encrypt(bytes, key)
        val two = EncryptedStateCodec.encrypt(bytes, key)
        assertFalse(one.contentEquals(two))
        assertArrayEquals(bytes, EncryptedStateCodec.decrypt(one, key))
        assertThrows(Exception::class.java) { EncryptedStateCodec.decrypt(one, Keys().create()) }
        assertThrows(Exception::class.java) { EncryptedStateCodec.decrypt(one.apply { this[4] = 2 }, key) }
    }
    @Test fun poisoningOneLiveStoreDoesNotPoisonItsSibling() {
        val faults = Files()
        DurableStateFile.open(File(temporary.root, "first"), Keys(), faults, true).use { first ->
            DurableStateFile.open(File(temporary.root, "second"), Keys(), Files(), true).use { second ->
                first.commit(byteArrayOf(1))
                second.commit(byteArrayOf(2))
                faults.failAt = "directory-sync"
                assertThrows(IOException::class.java) { first.commit(byteArrayOf(3)) }
                assertThrows(IllegalStateException::class.java) { first.load() }
                second.commit(byteArrayOf(4))
                assertArrayEquals(byteArrayOf(4), second.load())
            }
        }
    }
}
