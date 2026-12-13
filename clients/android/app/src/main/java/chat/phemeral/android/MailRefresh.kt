package chat.phemeral.android

/** One per relationship, driven only by its serial actor. Includes connection setup time. */
internal class MailRefresh {
    private var deadline: Long? = null
    var requested = false
        private set
    val active get() = deadline != null
    var disconnected = false
        private set

    fun connect() { disconnected = false }
    fun disconnect() { disconnected = true; finish() }
    fun begin(now: Long): Boolean {
        if (active || disconnected) return false
        deadline = now + 30_000
        return true
    }
    fun request(): Boolean {
        if (!active || requested) return false
        requested = true
        return true
    }
    fun expired(now: Long) = deadline?.let { now >= it } ?: false
    fun finish() { deadline = null; requested = false }
}

internal const val REFRESH_FAILED = "Couldn’t refresh. Pull down to retry."

// A reverseLayout LazyColumn can scroll forward while older items are above the viewport.
internal fun ClientUiState.canPull(olderAbove: Boolean) = mailbox && !olderAbove &&
    foreground && !fatal && !scanner && !refreshing && !needsPeerConfirmation && !disconnected
