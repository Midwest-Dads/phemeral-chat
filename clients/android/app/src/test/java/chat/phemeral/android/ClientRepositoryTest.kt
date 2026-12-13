package chat.phemeral.android

import java.io.File
import java.io.IOException
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.security.MessageDigest
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class ClientRepositoryTest {
    @get:Rule val temporary = TemporaryFolder()
    private val keys = mutableMapOf<String, SecretKey>()
    private var fault = ""
    private var failInitialization = false
    private fun store(name: String, create: Boolean): DurableStateFile {
        val directory = File(temporary.root, name)
        val custody = object : StateKeys {
            override fun exists() = keys.containsKey(name)
            override fun existing() = checkNotNull(keys[name])
            override fun create() = KeyGenerator.getInstance("AES").apply { init(256) }.generateKey().also { keys[name] = it }
        }
        val operations = object : DurableFileOps {
            private fun interrupt(stage: String) {
                if (name == "catalog" && fault == stage) throw IOException("injected")
            }
            override fun syncDirectory(directory: File) = interrupt(if (directory == temporary.root) "parent" else "directory")
            override fun writeAndSync(pending: File, bytes: ByteArray) {
                interrupt("write")
                super.writeAndSync(pending, bytes)
                interrupt("sync")
            }
            override fun replace(pending: File, state: File) {
                interrupt("rename")
                Files.move(pending.toPath(), state.toPath(), StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
                interrupt("replaced")
            }
        }
        return DurableStateFile.open(directory, custody, operations, create)
    }
    private fun DurableStateFile.put(text: String) = commit(MessageDigest.getInstance("SHA-256").digest(load()), text.toByteArray())
    private class Handle(val file: DurableStateFile) : AutoCloseable {
        var closed = false
        val phase get() = String(file.load())
        override fun close() { closed = true }
    }
    private var latest: Handle? = null
    private fun repository(create: Boolean) = ClientRepository.open(store("catalog", create), ::store, { file ->
        if (file.newlyCreated) {
            file.put("unpaired")
            if (failInitialization) throw IOException("injected")
        }
        Handle(file).also { latest = it }
    }, { it.phase == "deleted" })

    private fun legacy(phase: String): String {
        val id = java.util.UUID.randomUUID().toString()
        store(id, true).use { it.put(phase) }
        store("catalog", true).use { it.put(id) }
        return id
    }

    @Test fun migrationPreservesLegacyStateAcrossRepeatedReopen() {
        for (phase in listOf("confirmed:3", "display_offer", "display_reply", "unpaired", "deleted")) {
            val id = legacy(phase)
            repeat(2) {
                repository(false).use { repo ->
                    if (phase == "deleted") assertTrue(repo.ids.isEmpty()) else {
                        assertEquals(listOf(id), repo.ids)
                        assertEquals(phase, repo.handle(id)?.phase)
                    }
                }
            }
            store(id, false).use { assertEquals(phase, String(it.load())) }
            assertTrue(File(temporary.root, "catalog").deleteRecursively())
            keys.remove("catalog")
        }
    }

    @Test fun twoLiveStoresRetireOnlyExactTombstonedOwner() {
        val first = legacy("confirmed:3")
        val second = repository(false).use { repo ->
            val second = repo.add()
            val a = checkNotNull(repo.handle(first))
            val b = checkNotNull(repo.handle(second))
            assertNotSame(keys[first], keys[second])
            assertThrows(IllegalStateException::class.java) { repo.retire(first, a) }
            b.file.put("deleted")
            assertThrows(IllegalStateException::class.java) { repo.retire(first, b) }
            repo.retire(second, b)
            assertTrue(b.closed)
            assertFalse(a.closed)
            assertEquals("confirmed:3", a.phase)
            second
        }
        repository(false).use { assertEquals(listOf(first), it.ids); assertNotEquals(second, it.add()) }
    }

    @Test fun interruptedRetirementReconcilesOnNextOpen() {
        val survivor = repository(true).use { repo ->
            val retired = repo.add()
            val other = repo.add()
            repo.handle(retired)!!.file.put("deleted")
            other
        }
        repository(false).use { assertEquals(listOf(survivor), it.ids) }
    }

    @Test fun ambiguousCatalogCommitClosesNewHandleAndNeverRetriesLiveRepository() {
        val repo = repository(true)
        fault = "replaced"
        assertThrows(IOException::class.java) { repo.add() }
        assertTrue(latest!!.closed)
        assertThrows(IllegalStateException::class.java) { repo.add() }
        repo.close()
        fault = ""
        repository(false).use { assertEquals("unpaired", it.handle(it.ids.single())?.phase) }
    }

    @Test fun failedInitializationDoesNotPublishOrDisableSiblings() {
        val id = legacy("confirmed:2")
        repository(false).use { repo ->
            failInitialization = true
            assertThrows(IOException::class.java) { repo.add() }
            assertTrue(repo.canAdd)
            assertEquals(listOf(id), repo.ids)
            assertEquals("confirmed:2", repo.handle(id)?.phase)
        }
        repository(false).use { assertEquals(listOf(id), it.ids) }
    }

    @Test fun catalogFaultMatrixNeverResurrectsOrResets() {
        for (stage in listOf("write", "sync", "rename", "replaced", "directory", "parent")) {
            val id = legacy("confirmed:1")
            fault = stage
            assertThrows(IOException::class.java) { repository(false) }
            fault = ""
            repository(false).use { repo ->
                assertEquals("confirmed:1", repo.handle(id)?.phase)
                fault = stage
                assertThrows(IOException::class.java) { repo.add() }
                assertFalse(repo.canAdd)
            }
            fault = ""
            repository(false).use { repo ->
                val published = stage in listOf("replaced", "directory", "parent")
                assertEquals(if (published) 2 else 1, repo.ids.size)
                val other = if (published) repo.ids.last() else repo.add()
                val retiring = checkNotNull(repo.handle(other))
                retiring.file.put("deleted")
                fault = stage
                assertThrows(IOException::class.java) { repo.retire(other, retiring) }
                assertFalse(repo.canAdd)
            }
            fault = ""
            repository(false).use { repo ->
                assertEquals(listOf(id), repo.ids)
                assertEquals("confirmed:1", repo.handle(id)?.phase)
            }
            assertTrue(File(temporary.root, "catalog").deleteRecursively())
            keys.remove("catalog")
        }
    }

    @Test fun interruptedMigrationDoesNotReinitializeExistingState() {
        val id = legacy("confirmed:2")
        fault = "replaced"
        assertThrows(IOException::class.java) { repository(false) }
        assertTrue(latest!!.closed)
        fault = ""
        repository(false).use { assertEquals("confirmed:2", it.handle(id)?.phase) }
    }

    @Test fun missingReferencedStoreIsIsolatedNeverRecreated() {
        val ids = repository(true).use { listOf(it.add(), it.add()) }
        val path = File(temporary.root, ids.first())
        assertTrue(path.deleteRecursively())
        repository(false).use {
            assertEquals(ids, it.ids)
            assertNull(it.handle(ids.first()))
            assertNotNull(it.handle(ids.last()))
        }
        assertFalse(path.exists())
    }

    @Test fun unreadableLegacyStoreNeverUpgrades() {
        val id = legacy("confirmed:2")
        keys.remove(id)
        repository(false).use { assertFalse(it.canAdd); assertNull(it.handle(id)) }
        store("catalog", false).use { assertEquals(id, String(it.load())) }
    }

    @Test fun invalidCatalogIsNotAnInvitationToCreate() {
        val id = java.util.UUID.randomUUID().toString()
        for (bad in listOf("", "PC3:", "PC2:" + id + id, "PC2:../", id.dropLast(1), id + id)) {
            assertThrows(Exception::class.java) { ConversationCatalog.decode(bad.toByteArray()) }
        }
    }

    @Test fun settingsBeforeFirstChatAndSubsequentEditsOnlyAffectNewExchanges() {
        repository(true).use { repo ->
            repo.profile(store("profile", true), "a")
            val read = { repo.profile(store("profile", false)) }
            val id = repo.add()
            var sent: String? = null
            val apply: (String) -> Unit = { sent = it }
            assertTrue(preparePairingName("unpaired", read, apply))
            assertTrue(sent == "a")
            repo.profile(store("profile", false), "b")
            for (phase in listOf("display_offer", "display_reply", "confirmed")) {
                assertTrue(preparePairingName(phase, { error("unexpected read") }, apply))
                assertTrue(sent == "a")
            }
            assertTrue(preparePairingName("unpaired", read, apply))
            assertTrue(sent == "b")
            repo.profile(store("profile", false), "")
            assertTrue(preparePairingName("unpaired", read, apply))
            assertTrue(sent == "")
            assertTrue(repo.ids.single() == id)
            assertFalse(preparePairingName("unpaired", { throw IOException() }, { fail() }))
        }
        repository(false).use { assertTrue(it.profile(store("profile", false)).isEmpty()) }
    }

    @Test fun installationProfileIsIndependentOfRelationships() {
        repository(true).use { repo ->
            repo.add()
            assertEquals("", repo.profile(store("profile", true)))
            assertEquals("Andrew 🦊", repo.profile(store("profile", false), "Andrew 🦊"))
            repo.add()
        }
        repository(false).use { repo ->
            assertEquals("Andrew 🦊", repo.profile(store("profile", false)))
            assertEquals(2, repo.ids.size)
            assertEquals("", repo.profile(store("profile", false), ""))
        }
    }
    @Test fun labelsAreBoundedSingleLineUnicode() {
        assertTrue(validLabel(""))
        assertTrue(validLabel("🦊".repeat(12)))
        assertTrue(validLabel("李 👩‍💻"))
        for (value in listOf("🦊".repeat(13), "a\nb", "a\u202eb", "\u0000", "\uD800")) assertFalse(validLabel(value))
    }
}
