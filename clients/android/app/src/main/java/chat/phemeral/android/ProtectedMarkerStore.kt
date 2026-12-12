package chat.phemeral.android

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.system.Os
import android.system.OsConstants
import java.io.File
import java.io.FileOutputStream
import java.io.RandomAccessFile
import java.security.KeyStore
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey

/**
 * Android Keystore + authenticated atomic storage foundation, containing ONLY a synthetic marker.
 * Existing core Conversation's plaintext Linux store is deliberately not exposed to this app.
 * No local counter or Keystore key can prove resistance to privileged snapshot rollback.
 */
internal class ProtectedMarkerStore(context: Context) {
    private val directory = File(context.noBackupFilesDir, "protected-marker-v1")
    private val keyStore = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
    private val alias = "phemeral.storage.marker.v1"

    @Synchronized
    fun inspect(increment: Boolean = false): StorageMarker {
        // Directory existence records initialization intent. A partial initialization fails closed.
        val fresh = directory.mkdir()
        check(directory.isDirectory) { "Storage unavailable" }
        RandomAccessFile(File(directory, "lock"), "rw").use { file ->
            file.channel.tryLock().use { lock ->
                check(lock != null) { "Storage busy" }
                val state = File(directory, "state")
                val key: SecretKey
                val previous: StorageMarker
                if (fresh) {
                    check(!keyStore.containsAlias(alias) && !state.exists()) { "Unexpected existing key" }
                    key = createKey()
                    previous = MarkerCodec.fresh()
                    commit(previous, key)
                } else {
                    check(state.isFile && keyStore.containsAlias(alias)) { "State/key missing; do not reset" }
                    key = keyStore.getKey(alias, null) as? SecretKey ?: error("Key unavailable")
                    check(state.length() == MarkerCodec.ENCODED_BYTES.toLong()) { "Invalid state size" }
                    previous = MarkerCodec.decrypt(state.readBytes(), key)
                }
                return if (increment) previous.next().also { commit(it, key) } else previous
            }
        }
    }

    private fun createKey(): SecretKey = KeyGenerator.getInstance(
        KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore"
    ).apply {
        init(
            KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .setRandomizedEncryptionRequired(true)
                .build()
        )
    }.generateKey()

    private fun commit(marker: StorageMarker, key: SecretKey) {
        val bytes = MarkerCodec.encrypt(marker, key)
        val temporary = File(directory, "pending")
        FileOutputStream(temporary).use { output ->
            output.write(bytes)
            output.fd.sync()
        }
        Os.rename(temporary.path, File(directory, "state").path)
        // Publish only after the rename is durable. Errors after rename are ambiguous, never refund/reset.
        syncDirectory(directory)
        syncDirectory(directory.parentFile ?: error("Missing storage parent"))
    }

    private fun syncDirectory(file: File) {
        val fd = Os.open(file.path, OsConstants.O_RDONLY or OsConstants.O_DIRECTORY, 0)
        try { Os.fsync(fd) } finally { Os.close(fd) }
    }
}
