package chat.phemeral.android

internal enum class Page(val title: String) {
    HOME("Chats"), SETTINGS("Settings"), PAIR("Pair in person"), CODE("Show code"), SCAN("Scan code"),
    CHAT("Conversation"), DETAILS("Chat details"), ABOUT("About & safety"), STATUS("Phemeral")
}

// Only non-sensitive navigation intent lives in Compose. Never restore a route over a
// different relationship, a failed store, or an active camera session.
internal fun ClientUiState.page(requested: Page): Page = when {
    !foreground || fatal || !initialized -> Page.STATUS
    scanner -> Page.SCAN
    frames.isNotEmpty() -> Page.CODE
    requested == Page.ABOUT -> Page.ABOUT
    requested == Page.PAIR && phase in setOf("unpaired", "confirmed", "display_offer", "display_reply") -> Page.PAIR
    phase == "confirmed" && (requested == Page.CHAT || requested == Page.DETAILS) -> requested
    else -> Page.HOME
}

internal val ClientUiState.canStartExchange: Boolean get() = phase == "unpaired" ||
    (phase == "confirmed" && role == 0 && !needsPeerConfirmation)

internal fun validAllocation(first: Int, second: Int) =
    first in 1..399 && second in 1..399 && first + second <= 400

internal fun ClientUiState.canSend(text: String) = foreground && initialized && !fatal &&
    phase == "confirmed" && !scanner && peerReady && !busy && remaining > 0uL &&
    text.toByteArray(Charsets.UTF_8).size in 1..126

// Only the two screens used for the recording. All other versions fail closed.
internal fun Page.demoCaptureAllowed(version: String, debug: Boolean) =
    !debug && version == "0.0.5" && (this == Page.HOME || this == Page.CHAT)

internal fun ClientUiState.receive(lines: List<String>, reading: Boolean): ClientUiState =
    if (!foreground || fatal || lines.isEmpty()) this else copy(
        messages = (messages + lines.map { ChatLine(it, false) }).takeLast(100),
        unread = unread || !reading,
    )

internal fun ClientUiState.initialPage() = if (phase == "confirmed") Page.CHAT else Page.PAIR

internal fun ClientUiState.rowStatus(): String = when {
    fatal -> "Unavailable · reopen the app"
    !initialized -> "Opening…"
    phase == "confirmed" -> "$remaining sends left · $connection"
    phase == "unpaired" -> "Pair in person"
    else -> "Resume pairing"
}

internal fun Directory.label(id: String): String {
    val length = (6..id.length).first { n -> rows.keys.none { it != id && it.startsWith(id.take(n)) } }
    return "#${id.take(length)}"
}

internal fun ClientUiState.hidden() = copy(
    refreshing = false, peerName = "Peer", foreground = false, peerReady = false, connection = "Offline",
    scanner = false, scanTicket = null, actions = null, frames = emptyList(), messages = emptyList(),
    unread = false, privacyEpoch = privacyEpoch + 1,
)
