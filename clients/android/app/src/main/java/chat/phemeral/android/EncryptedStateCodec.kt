package chat.phemeral.android

import javax.crypto.Cipher
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Opaque Rust snapshots only; format/context authenticated, never deserialized in Kotlin. */
internal object EncryptedStateCodec {
    const val MAX_PLAINTEXT_BYTES = 16 * 1024 * 1024
    private val magic = byteArrayOf(0x50, 0x48, 0x53, 0x54, 0x01)
    private val context = "chat.phemeral.android/protected-client-state/v1".toByteArray(Charsets.US_ASCII)
    private const val NONCE_BYTES = 12
    private const val TAG_BYTES = 16
    const val MAX_ENCODED_BYTES = MAX_PLAINTEXT_BYTES + 5 + NONCE_BYTES + TAG_BYTES

    fun encrypt(plaintext: ByteArray, key: SecretKey): ByteArray {
        require(plaintext.size <= MAX_PLAINTEXT_BYTES) { "State size invalid" }
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        // The Keystore enforces provider-generated, randomized encryption IVs.
        cipher.init(Cipher.ENCRYPT_MODE, key)
        check(cipher.iv.size == NONCE_BYTES) { "Unexpected storage cipher" }
        cipher.updateAAD(context)
        cipher.updateAAD(magic)
        return magic + cipher.iv + cipher.doFinal(plaintext)
    }

    fun decrypt(encoded: ByteArray, key: SecretKey): ByteArray {
        require(encoded.size in (magic.size + NONCE_BYTES + TAG_BYTES)..MAX_ENCODED_BYTES) {
            "State size invalid"
        }
        require(encoded.copyOfRange(0, magic.size).contentEquals(magic)) { "State format invalid" }
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, key,
            GCMParameterSpec(TAG_BYTES * 8, encoded.copyOfRange(magic.size, magic.size + NONCE_BYTES)))
        cipher.updateAAD(context)
        cipher.updateAAD(magic)
        return cipher.doFinal(encoded, magic.size + NONCE_BYTES, encoded.size - magic.size - NONCE_BYTES)
    }
}
