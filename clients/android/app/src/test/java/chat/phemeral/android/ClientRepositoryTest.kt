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
    private var failCatalogAfterRename = false
    private fun store(name: String, create: Boolean): DurableStateFile {
        val directory = File(temporary.root, name)
        val custody = object : StateKeys {
            override fun exists() = keys.containsKey(name)
            override fun existing() = checkNotNull(keys[name])
            override fun create() = KeyGenerator.getInstance("AES").apply { init(256) }.generateKey().also { keys[name] = it }
        }
        val operations = object : DurableFileOps {
            override fun syncDirectory(directory: File) = Unit
            override fun replace(pending: File, state: File) {
                Files.move(pending.toPath(), state.toPath(), StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
                if (name == "catalog" && failCatalogAfterRename) throw IOException("injected")
            }
        }
        return DurableStateFile.open(directory, custody, operations, create)
    }
    private fun repository(create: Boolean) = ClientRepository.open(store("catalog", create)) { name, fresh -> store(name, fresh) }
    private fun DurableStateFile.put(text: String) = commit(MessageDigest.getInstance("SHA-256").digest(load()), text.toByteArray())
    private class Handle : AutoCloseable { var closed = false; override fun close() { closed = true } }

    @Test fun explicitReplacementPublishesOnlyInitializedDifferentStore() {
        lateinit var originalId: ByteArray
        val repo = repository(true)
        repo.active.put("deleted") // Stand-in for the native, durable tombstone.
        originalId = repo.active.identity()
        val newHandle = repo.createAfterDeletion { next ->
            assertFalse(originalId.contentEquals(next.identity()))
            assertArrayEquals(byteArrayOf(), next.load())
            next.put("unpaired")
            Handle()
        }
        assertFalse(newHandle.closed)
        newHandle.close()
        repo.close()
        repository(false).use { resumed ->
            assertFalse(originalId.contentEquals(resumed.active.identity()))
            assertEquals("unpaired", String(resumed.active.load()))
        }
    }
    @Test fun ambiguousCatalogCommitClosesNewHandleAndNeverRetriesLiveRepository() {
        val repo = repository(true)
        repo.active.put("deleted")
        val handle = Handle()
        failCatalogAfterRename = true
        assertThrows(IOException::class.java) { repo.createAfterDeletion { next -> next.put("unpaired"); handle } }
        assertTrue(handle.closed)
        assertThrows(IllegalStateException::class.java) { repo.createAfterDeletion { Handle() } }
        repo.close()
        failCatalogAfterRename = false
        repository(false).use { assertEquals("unpaired", String(it.active.load())) }
    }
    @Test fun missingReferencedStoreFailsRatherThanCreatingNew() {
        val repo = repository(true)
        repo.active.put("unpaired")
        val path = String(repo.active.identity(), Charsets.UTF_8)
        repo.close()
        assertTrue(File(path).deleteRecursively())
        assertThrows(IllegalStateException::class.java) { repository(false) }
        assertFalse(File(path).exists())
    }
    @Test fun installationProfileIsIndependentOfRelationshipAndPersists() {
        repository(true).use { repo ->
            repo.active.put("deleted")
            assertEquals("", repo.profile(store("profile", true)))
            assertEquals("Andrew 🦊", repo.profile(store("profile", false), "Andrew 🦊"))
            repo.createAfterDeletion { next -> next.put("unpaired"); Handle() }.close()
        }
        repository(false).use { repo ->
            assertEquals("Andrew 🦊", repo.profile(store("profile", false)))
            assertEquals("unpaired", String(repo.active.load()))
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
