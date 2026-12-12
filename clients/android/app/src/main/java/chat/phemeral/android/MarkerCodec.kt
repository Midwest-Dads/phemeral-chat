package chat.phemeral.android

import java.nio.ByteBuffer
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Synthetic marker only. Not a mobile pad-state serializer. */
internal data class StorageMarker(val id: ByteArray, val checks: Long) {
    fun next(): StorageMarker {
        check(checks in 0 until Long.MAX_VALUE) { "Marker counter exhausted" }
        return StorageMarker(id, checks + 1)
    }
}

internal object MarkerCodec {
    private val header = "PHST1".toByteArray(Charsets.US_ASCII)
    private val aad = "chat.phemeral.android/storage-marker/v1".toByteArray(Charsets.US_ASCII)
    private const val IV_BYTES = 12
    private const val BODY_BYTES = 24
    private const val TAG_BYTES = 16
    const val ENCODED_BYTES = 5 + IV_BYTES + BODY_BYTES + TAG_BYTES

    fun fresh(): StorageMarker = StorageMarker(ByteArray(16).also { SecureRandom().nextBytes(it) }, 0)

    fun encrypt(marker: StorageMarker, key: SecretKey): ByteArray {
        require(marker.id.size == 16 && marker.checks >= 0)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        // Android Keystore enforces randomized encryption; let the provider create the IV.
        cipher.init(Cipher.ENCRYPT_MODE, key)
        check(cipher.iv.size == IV_BYTES)
        cipher.updateAAD(header + aad)
        val body = ByteBuffer.allocate(BODY_BYTES).put(marker.id).putLong(marker.checks).array()
        return try {
            header + cipher.iv + cipher.doFinal(body)
        } finally {
            body.fill(0)
        }
    }

    fun decrypt(bytes: ByteArray, key: SecretKey): StorageMarker {
        require(bytes.size == ENCODED_BYTES && bytes.copyOfRange(0, header.size).contentEquals(header))
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, bytes.copyOfRange(5, 17)))
        cipher.updateAAD(header + aad)
        val body = cipher.doFinal(bytes.copyOfRange(17, bytes.size))
        return try {
            require(body.size == BODY_BYTES)
            val buffer = ByteBuffer.wrap(body)
            val id = ByteArray(16).also { buffer.get(it) }
            val count = buffer.long
            require(count >= 0)
            StorageMarker(id, count)
        } finally {
            body.fill(0)
        }
    }
}
