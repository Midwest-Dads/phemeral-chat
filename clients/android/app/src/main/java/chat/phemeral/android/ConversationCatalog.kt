package chat.phemeral.android

import java.util.UUID

/** Installation-local identifiers, never peer names or network identifiers. */
internal object ConversationCatalog {
    const val LIMIT = 12 // Bounds open stores, actors, transports and in-memory transcripts.
    private const val PREFIX = "PC2:"

    fun decode(bytes: ByteArray): List<String> {
        check(bytes.size in 1..(PREFIX.length + LIMIT * 36))
        val raw = bytes.toString(Charsets.US_ASCII)
        val payload = if (bytes.size == 36) raw else {
            check(raw.startsWith(PREFIX))
            raw.substring(PREFIX.length)
        }
        return payload.chunked(36).also { validate(it) }
    }

    fun encode(ids: List<String>): ByteArray {
        validate(ids)
        return (PREFIX + ids.joinToString("")).toByteArray(Charsets.US_ASCII)
    }

    private fun validate(ids: List<String>) {
        check(ids.size <= LIMIT && ids.distinct().size == ids.size)
        ids.forEach { check(it.length == 36 && UUID.fromString(it).toString() == it) }
    }
}
