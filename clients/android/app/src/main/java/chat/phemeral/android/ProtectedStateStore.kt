package chat.phemeral.android

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.system.Os
import android.system.OsConstants
import java.io.File
import java.security.KeyStore
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey

/** Android-specific key custody and directory durability. Never export a key or use backup storage. */
internal object ProtectedStateStore {
    fun open(context: Context): DurableStateFile {
        val directory = File(context.noBackupFilesDir, "client-state-v1")
        val keyStore = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        val alias = "phemeral.storage.client.v1"
        val keys = object : StateKeys {
            override fun exists() = keyStore.containsAlias(alias)
            override fun existing() = keyStore.getKey(alias, null) as? SecretKey ?: error("Key unavailable")
            override fun create(): SecretKey {
                check(!exists()) { "Key already exists" }
                return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply {
                    init(KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                        .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                        .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                        .setKeySize(256)
                        .setRandomizedEncryptionRequired(true)
                        .build())
                }.generateKey()
            }
        }
        val files = object : DurableFileOps {
            override fun replace(pending: File, state: File) = Os.rename(pending.path, state.path)
            override fun syncDirectory(directory: File) {
                val fd = Os.open(directory.path, OsConstants.O_RDONLY or OsConstants.O_DIRECTORY, 0)
                try { Os.fsync(fd) } finally { Os.close(fd) }
            }
        }
        // Only a genuinely absent directory AND absent key is a first install. Any other mismatch fails.
        val firstUse = !directory.exists() && !keys.exists()
        return DurableStateFile.open(directory, keys, files, create = firstUse)
    }
}
