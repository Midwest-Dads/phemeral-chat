package chat.phemeral.android

import android.content.Context
import java.util.UUID
import java.security.MessageDigest

/**
 * Authenticated, lifetime-locked active-store catalog. A deleted relationship remains a tombstone.
 * Only a second explicit user action creates a NEW store/key; errors never trigger replacement.
 */
internal class ClientRepository private constructor(
    private val catalog: DurableStateFile,
    private val openStore: (String, Boolean) -> DurableStateFile,
    var active: DurableStateFile,
) : AutoCloseable {
    private var failed = false

    // Separate installation profile. Never replace a relationship or its catalog
    // to recover an unavailable profile. No names in file paths or key aliases.
    internal fun profile(context: Context, replacement: String? = null): String =
        profile(ProtectedStateStore.open(context, "client-profile-v1", "phemeral.storage.client.profile.v1"), replacement)

    internal fun profile(file: DurableStateFile, replacement: String? = null): String = file.use {
        check(!failed)
        val previous = it.load()
        if (!it.newlyCreated) check(previous.size in 1..49 && previous.first() == 1.toByte())
        val name = replacement ?: if (it.newlyCreated) "" else previous.decodeToString(1, throwOnInvalidSequence = true)
        require(validLabel(name) && name == name.trim())
        if (it.newlyCreated || replacement != null) {
            it.commit(MessageDigest.getInstance("SHA-256").digest(previous), byteArrayOf(1) + name.encodeToByteArray())
        }
        name
    }

    /** Caller must first verify the old native client's durable phase is deleted and destroy it. */
    fun <T : AutoCloseable> createAfterDeletion(initialize: (DurableStateFile) -> T): T {
        check(!failed) { "Storage unavailable" }
        val identifier = UUID.randomUUID().toString()
        var nextStore: DurableStateFile? = null
        var nextClient: T? = null
        try {
            nextStore = openStore(identifier, true)
            nextClient = initialize(nextStore)
            // Publish catalog only AFTER new core initialization committed durably.
            catalog.commit(MessageDigest.getInstance("SHA-256").digest(catalog.load()), identifier.toByteArray(Charsets.US_ASCII))
            val previous = active
            active = nextStore
            previous.close()
            return nextClient
        } catch (failure: Exception) {
            failed = true
            try { nextClient?.close() } catch (cleanup: Exception) { failure.addSuppressed(cleanup) }
            try { nextStore?.close() } catch (cleanup: Exception) { failure.addSuppressed(cleanup) }
            throw failure
        }
    }

    override fun close() {
        failed = true
        try { active.close() } finally { catalog.close() }
    }

    companion object {
        fun open(context: Context): ClientRepository {
            val catalog = ProtectedStateStore.open(context, "client-catalog-v1", "phemeral.storage.client.catalog.v1")
            return open(catalog) { id, create ->
                ProtectedStateStore.open(context, "client-$id", "phemeral.storage.client.relationship.$id", create)
            }
        }

        internal fun open(catalog: DurableStateFile, factory: (String, Boolean) -> DurableStateFile): ClientRepository {
            var store: DurableStateFile? = null
            try {
                val id = if (catalog.newlyCreated) UUID.randomUUID().toString() else {
                    val bytes = catalog.load()
                    check(bytes.size == 36) { "Catalog invalid" }
                    String(bytes, Charsets.US_ASCII).also { check(UUID.fromString(it).toString() == it) { "Catalog invalid" } }
                }
                store = factory(id, catalog.newlyCreated)
                if (catalog.newlyCreated) catalog.commit(MessageDigest.getInstance("SHA-256").digest(byteArrayOf()), id.toByteArray(Charsets.US_ASCII))
                return ClientRepository(catalog, factory, store)
            } catch (failure: Exception) {
                try { store?.close() } catch (cleanup: Exception) { failure.addSuppressed(cleanup) }
                try { catalog.close() } catch (cleanup: Exception) { failure.addSuppressed(cleanup) }
                throw failure
            }
        }
    }
}
