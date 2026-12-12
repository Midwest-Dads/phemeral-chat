package chat.phemeral.android

import java.util.Base64

/** ASCII QR envelope only. Rust remains authoritative for frame digest, bounds and transcript. */
internal object OpticalEnvelope {
    const val PREFIX = "PH1:"
    const val MIN_FRAME_BYTES = 71
    const val MAX_FRAME_BYTES = 198
    const val MAX_TEXT_CHARS = 268

    fun encode(frame: ByteArray): String {
        require(frame.size in MIN_FRAME_BYTES..MAX_FRAME_BYTES) { "Invalid optical frame size" }
        return PREFIX + Base64.getEncoder().encodeToString(frame)
    }

    fun decode(text: String): ByteArray {
        require(text.length <= MAX_TEXT_CHARS && text.startsWith(PREFIX)) { "Not a Phemeral frame" }
        val body = text.substring(PREFIX.length)
        val frame = Base64.getDecoder().decode(body)
        require(frame.size in MIN_FRAME_BYTES..MAX_FRAME_BYTES &&
            Base64.getEncoder().encodeToString(frame) == body) { "Invalid optical encoding" }
        return frame
    }
}
