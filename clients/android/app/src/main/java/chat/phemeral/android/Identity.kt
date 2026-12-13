package chat.phemeral.android

// Keep in sync with the optical codec. Permit emoji joiners but not bidi
// overrides, embedded line breaks or malformed UTF-16 from a pasted label.
internal fun validLabel(value: String): Boolean = value.length <= 48 &&
    value.none { it.isISOControl() || it == '\u061c' || it == '\u200b' || it in '\u200e'..'\u200f' ||
        it in '\u2028'..'\u202e' || it in '\u2060'..'\u206f' || it == '\ufeff' } &&
    value.encodeToByteArray().let { it.size <= 48 && it.decodeToString() == value }

// Rust resolves local nicknames over the committed peer name. Never substitute our own profile.
internal fun chatTitle(resolvedPeer: String, foreground: Boolean): String =
    if (foreground && resolvedPeer.isNotBlank()) resolvedPeer else "Peer"

// An empty name still opts into PHO2. A read failure is not an empty name.
internal fun preparePairingName(phase: String, read: () -> String, apply: (String) -> Unit): Boolean {
    if (phase != "unpaired") return true
    val name = try { read() } catch (_: Exception) { return false }
    apply(name)
    return true
}
