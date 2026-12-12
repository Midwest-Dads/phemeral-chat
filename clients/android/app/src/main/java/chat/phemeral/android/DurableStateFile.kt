package chat.phemeral.android

import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.RandomAccessFile
import java.nio.channels.FileLock
import java.security.MessageDigest
import javax.crypto.SecretKey

internal interface StateKeys {
    fun exists(): Boolean
    fun create(): SecretKey
    fun existing(): SecretKey
}

/** Separate fault-injection boundary: a successful return must mean durability, not a queued write. */
internal interface DurableFileOps {
    fun syncDirectory(directory: File)
    fun replace(pending: File, state: File)
    fun writeAndSync(pending: File, bytes: ByteArray) {
        FileOutputStream(pending).use { output -> output.write(bytes); output.fd.sync() }
    }
}

/**
 * One lifetime lock per client. A failed read/write poisons this object; no retry/refund/reset.
 * A crash may leave pending bytes or a partially initialized directory. Neither authorizes new state.
 * Encryption and fsync do NOT detect a privileged rollback to a previous valid whole-device snapshot.
 */
internal class DurableStateFile private constructor(
    private val directory: File,
    private val key: SecretKey,
    private val files: DurableFileOps,
    private val lockFile: RandomAccessFile,
    private val lock: FileLock,
    val newlyCreated: Boolean,
) : AutoCloseable {
    private var poisoned = false
    private var closed = false
    private val state = File(directory, "state")

    @Synchronized
    fun identity(): ByteArray = guarded {
        directory.canonicalPath.toByteArray(Charsets.UTF_8).also { check(it.size in 1..4096) { "Storage identity invalid" } }
    }

    @Synchronized
    fun load(): ByteArray = guarded {
        val size = state.length()
        check(state.isFile && size in 1..EncryptedStateCodec.MAX_ENCODED_BYTES.toLong()) { "State unavailable" }
        // Bound the actual stream too, not merely a preceding stat (TOCTOU defense in depth).
        val encoded = FileInputStream(state).use { input ->
            val data = ByteArray(size.toInt())
            var offset = 0
            while (offset < data.size) {
                val count = input.read(data, offset, data.size - offset)
                check(count > 0) { "State truncated" }
                offset += count
            }
            check(input.read() == -1) { "State size changed" }
            data
        }
        EncryptedStateCodec.decrypt(encoded, key).also {
            check(newlyCreated || it.isNotEmpty()) { "Uninitialized state; no reset performed" }
        }
    }

    @Synchronized
    fun commit(expectedHash: ByteArray, bytes: ByteArray) = guarded {
        check(bytes.isNotEmpty() && expectedHash.size == 32) { "State commit invalid" }
        val current = load()
        try {
            val actual = MessageDigest.getInstance("SHA-256").digest(current)
            check(MessageDigest.isEqual(actual, expectedHash)) { "Stale state; no write performed" }
        } finally { current.fill(0) }
        // Read, compare and durable replacement are under the SAME object monitor and lifetime file lock.
        writeState(bytes)
    }

    private fun writeState(bytes: ByteArray) {
        val encrypted = EncryptedStateCodec.encrypt(bytes, key)
        val pending = File(directory, "pending")
        files.writeAndSync(pending, encrypted)
        files.replace(pending, state)
        // A failure here is ambiguous even if the new file can be read. Never report commit success.
        files.syncDirectory(directory)
        files.syncDirectory(directory.parentFile ?: error("State parent unavailable"))
    }

    private inline fun <T> guarded(operation: () -> T): T {
        check(!closed && !poisoned) { "Storage closed or failed; reopen required" }
        try { return operation() } catch (failure: Exception) { poisoned = true; throw failure }
    }

    @Synchronized
    override fun close() {
        if (!closed) {
            closed = true
            try { lock.release() } finally { lockFile.close() }
        }
    }

    companion object {
        /** create=true is permitted only after an explicit first-use decision, never as error recovery. */
        fun open(directory: File, keys: StateKeys, files: DurableFileOps, create: Boolean): DurableStateFile {
            val fresh = if (create) {
                check(!keys.exists()) { "Existing key; no reset performed" }
                check(directory.mkdir()) { "Existing state or storage unavailable; no reset performed" }
                files.syncDirectory(directory.parentFile ?: error("State parent unavailable"))
                true
            } else {
                check(directory.isDirectory && keys.exists()) { "State/key unavailable; no reset performed" }
                false
            }
            val lockFile = RandomAccessFile(File(directory, "lock"), "rw")
            var lock: FileLock? = null
            try {
                lock = lockFile.channel.tryLock()
                check(lock != null) { "Storage already open" }
                val key = if (fresh) keys.create() else keys.existing()
                val store = DurableStateFile(directory, key, files, lockFile, lock, fresh)
                if (fresh) store.writeState(byteArrayOf()) else store.load().fill(0)
                return store
            } catch (failure: Exception) {
                try { lock?.release() } catch (cleanup: Exception) { failure.addSuppressed(cleanup) }
                try { lockFile.close() } catch (cleanup: Exception) { failure.addSuppressed(cleanup) }
                // Deliberately leave initialization intent/state/key intact. Never silently reset.
                throw failure
            }
        }
    }
}
