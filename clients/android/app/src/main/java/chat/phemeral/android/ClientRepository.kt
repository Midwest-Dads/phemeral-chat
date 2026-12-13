package chat.phemeral.android

import android.content.Context
import java.util.UUID
import java.security.MessageDigest

/** Serialized on the coordinator worker. Native ownership ends before its lifetime lock. */
internal class ClientRepository<T : AutoCloseable> private constructor(
    private val catalog: DurableStateFile,
    private val openStore: (String, Boolean) -> DurableStateFile,
    private val initialize: (DurableStateFile) -> T,
    private val deleted: (T) -> Boolean,
) : AutoCloseable {
    private class Entry<T : AutoCloseable>(val store: DurableStateFile, val handle: T) : AutoCloseable {
        override fun close() = try { handle.close() } finally { store.close() }
    }
    private val entries = mutableMapOf<String, Entry<T>>()
    private var failed = false
    private var snapshot = byteArrayOf()
    var ids = emptyList<String>()
        private set
    fun handle(id: String): T? = entries[id]?.handle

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

    private fun acquire(id: String, fresh: Boolean): Entry<T> {
        val store = openStore(id, fresh)
        try {
            return Entry(store, initialize(store))
        } catch (failure: Throwable) {
            store.close()
            throw failure
        }
    }

    private fun restore() {
        snapshot = catalog.load()
        if (catalog.newlyCreated) {
            check(snapshot.isEmpty())
            publish(emptyList())
            return
        }
        val previous = ConversationCatalog.decode(snapshot)
        val retained = previous.filter { id ->
            val entry = try {
                acquire(id, false)
            } catch (_: Exception) {
                // Keep the exact reference unavailable. Never create a replacement.
                return@filter true
            }
            entries[id] = entry
            val retired = try { deleted(entry.handle) } catch (_: Exception) {
                entries.remove(id)?.close()
                return@filter true
            }
            if (retired) entries.remove(id)?.close()
            !retired
        }
        ids = retained
        // Never upgrade an unreadable legacy store. Defer until it can be validated.
        if (snapshot.size == 36 && retained.any { it !in entries }) {
            failed = true
        } else if (snapshot.size == 36 || retained != previous) publish(retained)
    }

    val canAdd get() = !failed && ids.size < ConversationCatalog.LIMIT

    private fun publish(next: List<String>) {
        check(!failed)
        failed = true // No further mutations if CAS, rename or sync is ambiguous.
        val bytes = ConversationCatalog.encode(next)
        catalog.commit(MessageDigest.getInstance("SHA-256").digest(snapshot), bytes)
        snapshot = bytes
        ids = next
        failed = false
    }

    fun add(): String {
        check(canAdd)
        val id = UUID.randomUUID().toString()
        check(id !in ids)
        val entry = acquire(id, true)
        try {
            check(!deleted(entry.handle))
            val initialized = entry.store.load()
            try { check(initialized.isNotEmpty()) } finally { initialized.fill(0) }
            publish(ids + id)
            entries[id] = entry
            return id
        } catch (failure: Throwable) {
            entry.close()
            throw failure
        }
    }

    /** Native deletion must have committed; restore also reconciles interrupted retirement. */
    fun retire(id: String, owner: T) {
        check(!failed && handle(id) === owner && deleted(owner))
        publish(ids - id)
        entries.remove(id)?.close()
    }

    override fun close() {
        failed = true
        try { entries.values.forEach { runCatching { it.close() } } } finally { catalog.close() }
    }

    companion object {
        fun open(context: Context): ClientRepository<NativeClientHandle> = open(
            ProtectedStateStore.open(context, "client-catalog-v1", "phemeral.storage.client.catalog.v1"),
            { id, create -> ProtectedStateStore.open(context, "client-$id", "phemeral.storage.client.relationship.$id", create) },
            { NativeClientHandle.open(it) }, { it.client.status().phase == "deleted" }
        )

        internal fun <T : AutoCloseable> open(
            catalog: DurableStateFile, factory: (String, Boolean) -> DurableStateFile,
            initialize: (DurableStateFile) -> T, deleted: (T) -> Boolean,
        ): ClientRepository<T> {
            val repo = ClientRepository(catalog, factory, initialize, deleted)
            try { repo.restore(); return repo } catch (failure: Throwable) {
                repo.close()
                throw failure
            }
        }
    }
}
