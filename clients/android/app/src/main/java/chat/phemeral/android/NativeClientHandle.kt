package chat.phemeral.android

import uniffi.phemeral_ffi.MobileClient
import uniffi.phemeral_ffi.MobileException
import uniffi.phemeral_ffi.MobileStorage

/** Keep callbacks strongly reachable until the native client has been explicitly destroyed. */
internal class NativeClientHandle private constructor(
    val client: MobileClient,
    private val storage: MobileStorage,
) : AutoCloseable {
    fun setUsername(value: String) = client.setUsername(value)
    fun renamePeer(value: String) = client.renamePeer(value)
    override fun close() = client.close()

    companion object {
        fun open(file: DurableStateFile): NativeClientHandle {
            val callbacks = object : MobileStorage {
                override fun identity(): ByteArray = try { file.identity() } catch (_: Exception) {
                    throw MobileException.Storage()
                }
                override fun load(): ByteArray = try { file.load() } catch (_: Exception) {
                    throw MobileException.Storage()
                }
                override fun commit(expectedHash: ByteArray, bytes: ByteArray) {
                    try { file.commit(expectedHash, bytes) } catch (_: Exception) { throw MobileException.Storage() }
                    finally { bytes.fill(0); expectedHash.fill(0) }
                }
            }
            val client = if (file.newlyCreated) MobileClient.create(callbacks) else MobileClient.resume(callbacks)
            return NativeClientHandle(client, callbacks)
        }
    }
}
