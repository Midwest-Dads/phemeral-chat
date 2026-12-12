package chat.phemeral.android

/** Local UI/callback capability only; never a crypto/network identifier or an equality-based owner. */
internal open class LifetimeTicket<T : Any>(val epoch: Long, val owner: T) {
    fun matches(currentEpoch: Long, currentOwner: T?, visible: Boolean): Boolean =
        visible && epoch == currentEpoch && owner === currentOwner
}
