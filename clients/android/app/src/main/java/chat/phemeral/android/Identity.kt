package chat.phemeral.android

// Keep in sync with the optical codec. Permit emoji joiners but not bidi
// overrides, embedded line breaks or malformed UTF-16 from a pasted label.
internal fun validLabel(value: String): Boolean = value.length <= 48 &&
    value.none { it.isISOControl() || it == '\u061c' || it == '\u200b' || it in '\u200e'..'\u200f' ||
        it in '\u2028'..'\u202e' || it in '\u2060'..'\u206f' || it == '\ufeff' } &&
    value.encodeToByteArray().let { it.size <= 48 && it.decodeToString() == value }
