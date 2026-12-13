package chat.phemeral.android

import android.app.Application
import android.os.SystemClock
import androidx.lifecycle.AndroidViewModel
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import java.util.concurrent.atomic.AtomicReference
import kotlin.random.Random
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.launch
import uniffi.phemeral_ffi.MobileException
import uniffi.phemeral_ffi.NetworkUpdate

internal class ActionTicket(epoch: Long, owner: NativeClientHandle) : LifetimeTicket<NativeClientHandle>(epoch, owner)
internal class ScanTicket(epoch: Long, owner: NativeClientHandle) : LifetimeTicket<NativeClientHandle>(epoch, owner) {
    val started = AtomicBoolean(false)
    val nativeGeneration = AtomicReference<ULong?>(null)
}
internal data class ChatLine(val text: String, val outgoing: Boolean)
internal data class ClientUiState(
    val username: String = "",
    val peerName: String = "Peer",
    val profileUnavailable: Boolean = false,
    val initialized: Boolean = false,
    val fatal: Boolean = false,
    val phase: String = "opening",
    val role: Int = 0,
    val remaining: ULong = 0u,
    val needsPeerConfirmation: Boolean = true,
    val foreground: Boolean = false,
    val peerReady: Boolean = false,
    val connection: String = "Offline",
    val notice: String = "Opening protected state…",
    val busy: Boolean = true,
    val scanner: Boolean = false,
    val scanTicket: ScanTicket? = null,
    val actions: ActionTicket? = null,
    val scanned: Int = 0,
    val scanTotal: Int = 0,
    val frames: List<ByteArray> = emptyList(),
    val messages: List<ChatLine> = emptyList(),
    val privacyEpoch: Long = 0,
)

/** One native authority, one actor, one lifetime storage lock. No plaintext saved-state or work queue. */
class ClientViewModel(application: Application) : AndroidViewModel(application) {
    private val worker = Executors.newSingleThreadExecutor().asCoroutineDispatcher()
    private val scope = CoroutineScope(SupervisorJob() + worker)
    private val commands = Channel<Command>(32)
    private val lifecycleLock = Any()
    private val foreground = AtomicBoolean(false)
    private val alive = AtomicBoolean(true)
    private val sequence = AtomicLong(0)
    private val active = AtomicReference<Connection?>(null)
    private val mutableState = MutableStateFlow(ClientUiState())
    internal val state = mutableState.asStateFlow()
    private var repository: ClientRepository? = null
    @Volatile private var handle: NativeClientHandle? = null
    private val scanEpoch = AtomicLong(0)
    private val actionEpoch = AtomicLong(0)
    private var actionTicket: ActionTicket? = null
    private var nativeGeneration: Pair<NativeClientHandle, ULong>? = null
    private var username = ""
    private var wantConnection = false
    private var retryAt = 0L
    private var failures = 0
    private var lastStarted = 0L

    private class Connection(val id: Long, val owner: NativeClientHandle) {
        val generation = AtomicReference<ULong?>(null)
        val live = AtomicBoolean(true)
        lateinit var transport: RelayTransport
    }
    private sealed interface Command {
        data class User(val ticket: ActionTicket, val operation: Command) : Command
        data object Wake : Command
        data object Tick : Command
        class Name(val peer: Boolean, val value: String) : Command
        data class Begin(val alice: Int, val bob: Int) : Command
        data class Scan(val ticket: ScanTicket, val generation: ULong, val bytes: ByteArray) : Command
        data class ScanStart(val ticket: ScanTicket) : Command
        data class ScanReset(val ticket: ScanTicket, val epoch: Long) : Command
        data object Redisplay : Command
        data object Connect : Command
        data object Disconnect : Command
        data class Opened(val connection: Connection) : Command
        data class Binary(val connection: Connection, val generation: ULong, val bytes: ByteArray) : Command
        data class Closed(val connection: Connection, val generation: ULong?) : Command
        data class Send(val connection: Connection, val text: String) : Command
        data object Delete : Command
        data object NewAfterDeletion : Command
    }

    init {
        scope.launch {
            try {
                repository = ClientRepository.open(getApplication())
                handle = NativeClientHandle.open(checkNotNull(repository).active)
                loadProfile()
                refresh()
                for (command in commands) {
                    if (!alive.get()) break
                    try {
                        if (active.get()?.live?.get() != true) invalidateNative()
                        if (!mutableState.value.fatal) execute(command)
                    } catch (_: MobileException.Storage) { fatalStorage() }
                    catch (_: MobileException.UnsupportedOpticalVersion) { refresh("Unsupported pairing version. Use matching builds on both phones. Saved state was kept.") }
                    catch (_: MobileException.Stale) { /* Old callback only: never close the current client/socket. */ }
                    catch (_: MobileException.Busy) { mutableState.update { it.copy(busy = false, notice = "Operation busy. No automatic message retry was scheduled.") } }
                    catch (_: MobileException) { rejected(command) }
                    catch (_: Exception) { fatalStorage() }
                    finally { releaseCommand(command) }
                }
            } catch (_: Exception) { fatalStorage() }
            catch (_: LinkageError) { fatalStorage() }
            finally {
                synchronized(lifecycleLock) { alive.set(false); foreground.set(false); stopCurrentSocket() }
                commands.close()
                while (true) releaseCommand(commands.tryReceive().getOrNull() ?: break)
                scope.cancel()
                try { handle?.close() } finally { try { repository?.close() } finally { worker.close() } }
            }
        }
        scope.launch {
            while (alive.get()) { delay(3_000); commands.trySend(Command.Tick) }
        }
    }

    internal fun setForeground(value: Boolean) {
        synchronized(lifecycleLock) {
            foreground.set(value)
            if (!value) stopCurrentSocket()
        }
        if (!value) {
            scanEpoch.incrementAndGet()
            actionEpoch.incrementAndGet()
            mutableState.update { it.copy(username = "", peerName = "Peer", foreground = false, peerReady = false, connection = "Offline",
                scanner = false, scanTicket = null, actions = null, frames = emptyList(), messages = emptyList(), privacyEpoch = it.privacyEpoch + 1) }
        } else mutableState.update { it.copy(foreground = true) }
        commands.trySend(Command.Wake)
    }
    private fun valid(ticket: ActionTicket): Boolean = alive.get() && ticket.matches(actionEpoch.get(), handle, foreground.get())
    private fun user(ticket: ActionTicket?, command: Command): Boolean = ticket != null && valid(ticket) && submit(Command.User(ticket, command))
    private fun loadProfile(replacement: String? = null): Boolean {
        try {
            username = checkNotNull(repository).profile(getApplication<Application>(), replacement)
        } catch (_: Exception) {
            mutableState.update { it.copy(profileUnavailable = true) }
            return false
        }
        checkNotNull(handle).setUsername(username)
        mutableState.update { it.copy(profileUnavailable = false) }
        return true
    }
    internal fun saveName(ticket: ActionTicket?, peer: Boolean, value: String) =
        validLabel(value) && user(ticket, Command.Name(peer, value.trim()))
    internal fun begin(ticket: ActionTicket?, alice: Int, bob: Int) = user(ticket, Command.Begin(alice, bob))
    internal fun scan(ticket: ScanTicket, bytes: ByteArray) {
        val generation = ticket.nativeGeneration.get()
        if (generation == null || !currentScan(ticket) || !submit(Command.Scan(ticket, generation, bytes))) bytes.fill(0)
    }
    internal fun scanTicket(actions: ActionTicket?): ScanTicket? {
        if (actions == null || !valid(actions) || mutableState.value.fatal) return null
        mutableState.update { it.copy(scanner = false) }
        return ScanTicket(scanEpoch.incrementAndGet(), actions.owner)
    }
    internal fun startScanner(ticket: ScanTicket) = submit(Command.ScanStart(ticket))
    internal fun resetScanner(ticket: ActionTicket?, scan: ScanTicket?): Boolean {
        if (ticket == null || scan == null || !valid(ticket) || scan.owner !== ticket.owner || mutableState.value.scanTicket !== scan) return false
        return user(ticket, Command.ScanReset(scan, scanEpoch.incrementAndGet()))
    }
    internal fun closeCode(displayed: List<ByteArray>) {
        mutableState.update { if (it.frames === displayed) it.copy(frames = emptyList()) else it }
    }
    internal fun redisplay(ticket: ActionTicket?) = user(ticket, Command.Redisplay)
    internal fun connect(ticket: ActionTicket?) = user(ticket, Command.Connect)
    internal fun disconnect(ticket: ActionTicket?) {
        if (ticket == null || !valid(ticket)) return
        active.get()?.takeIf { it.owner === ticket.owner }?.let { closeConnection(it) }
        mutableState.update { it.copy(peerReady = false, connection = "Offline") }
        user(ticket, Command.Disconnect)
    }
    internal fun send(ticket: ActionTicket?, text: String): Boolean {
        if (ticket == null || !valid(ticket)) return false
        val connection = active.get() ?: return false
        if (connection.owner !== ticket.owner || text.isEmpty() || text.toByteArray(Charsets.UTF_8).size > 126 || !mutableState.value.peerReady) return false
        return user(ticket, Command.Send(connection, text))
    }
    internal fun delete(ticket: ActionTicket?) = user(ticket, Command.Delete)
    internal fun newAfterDeletion(ticket: ActionTicket?) = user(ticket, Command.NewAfterDeletion)
    internal fun cameraUnavailable(ticket: ScanTicket) {
        if (ticket.epoch == scanEpoch.get() && ticket.owner === handle) mutableState.update {
            it.copy(scanner = false, notice = "Camera unavailable. Check permission and try again.")
        }
    }

    private fun releaseCommand(command: Command) {
        when (command) {
            is Command.Scan -> command.bytes.fill(0)
            is Command.Binary -> command.bytes.fill(0)
            is Command.User -> releaseCommand(command.operation)
            else -> Unit
        }
    }
    private fun submit(command: Command): Boolean = alive.get() && foreground.get() && commands.trySend(command).isSuccess
    private fun isCurrent(connection: Connection) = foreground.get() && connection.owner === handle && connection.live.get() && active.get() === connection
    private fun client() = checkNotNull(handle).client

    private fun currentScan(ticket: ScanTicket): Boolean = alive.get() && ticket.matches(scanEpoch.get(), handle, foreground.get())
    private fun execute(command: Command, actions: ActionTicket? = null) {
        when (command) {
            is Command.User -> { if (valid(command.ticket)) execute(command.operation, command.ticket) }
            Command.Wake -> { if (!foreground.get()) invalidateNative(); refresh(); maybeConnect() }
            Command.Tick -> {
                val connection = active.get()
                if (connection != null && isCurrent(connection)) connection.generation.get()?.let { applyUpdate(connection, client().tick(it)) }
                else { invalidateNative(); refresh(); maybeConnect() }
            }
            is Command.Opened -> if (isCurrent(command.connection)) {
                val address = RelayAddress.parse(BuildConfig.RELAY_ENDPOINT, BuildConfig.TEST_RELAY)
                val start = client().connectRelay(address.origin)
                nativeGeneration = command.connection.owner to start.generation
                command.connection.generation.set(start.generation)
                if (!isCurrent(command.connection) || !command.connection.transport.send(start.packet)) closeConnection(command.connection)
                refresh()
            }
            is Command.Binary -> if (isCurrent(command.connection) && command.connection.generation.get() == command.generation) {
                applyUpdate(command.connection, client().relayMessage(command.generation, command.bytes))
            }
            is Command.Closed -> {
                if (command.connection.owner !== handle) return
                // Generation is scoped to a native instance. Never invoke a replacement client's session.
                if (command.connection.owner === handle) command.generation?.let { command.connection.owner.client.networkClosed(it) }
                if (command.connection.id == sequence.get()) {
                    failures = (failures + 1).coerceAtMost(5)
                    retryAt = SystemClock.elapsedRealtime() + (1_000L shl failures).coerceAtMost(30_000) + Random.nextLong(1_000)
                    refresh("Disconnected. Any attempted delivery remains unconfirmed.")
                }
            }
            Command.Connect -> {
                scanEpoch.incrementAndGet()
                mutableState.update { it.copy(scanner = false, scanTicket = null) }
                wantConnection = true; retryAt = 0; maybeConnect()
            }
            Command.Disconnect -> { wantConnection = false; stopCurrentSocket(); invalidateNative(); refresh("Offline. No messages are queued for later.") }
            is Command.Send -> if (isCurrent(command.connection)) {
                val generation = command.connection.generation.get() ?: return
                mutableState.update { it.copy(busy = true) }
                // Rust checks confirmed+fresh peer readiness and commits consumption BEFORE returning.
                val packet = client().prepareMessage(generation, command.text)
                val queued = isCurrent(command.connection) && command.connection.transport.send(packet)
                mutableState.update {
                    it.copy(messages = if (foreground.get()) (it.messages + ChatLine(command.text, true)).takeLast(100) else emptyList())
                }
                refresh(if (queued) "Delivery unconfirmed. Never automatically retried." else "Delivery unconfirmed; the reserved slot is spent.")
            }
            is Command.Name -> {
                if (command.peer) {
                    checkNotNull(handle).renamePeer(command.value)
                    refresh("Name updated on this phone only.")
                } else if (!mutableState.value.scanner && loadProfile(command.value)) {
                    refresh("Username saved for future pairings.")
                } else refresh("Username not updated. Check your saved name before pairing.")
            }
            is Command.Begin -> if (foreground.get()) {
                require(validAllocation(command.alice, command.bob))
                stopForPairing()
                mutableState.update { it.copy(busy = true) }
                val frames = client().beginPairing(command.alice.toUShort(), command.bob.toUShort())
                showFrames(frames, "Display this privately to your intended peer, then scan their reply.", actions = actions)
            }
            is Command.ScanStart -> if (currentScan(command.ticket)) {
                if (!command.ticket.started.compareAndSet(false, true)) return
                stopForPairing(invalidateScanner = false)
                command.ticket.nativeGeneration.set(command.ticket.owner.client.resetScanner())
                synchronized(lifecycleLock) {
                    if (currentScan(command.ticket)) mutableState.update { it.copy(scanner = true, scanTicket = command.ticket, frames = emptyList(), scanned = 0, scanTotal = 0, notice = "Scan only your intended peer's private Phemeral exchange.") }
                }
                refresh()
            }
            is Command.Scan -> if (mutableState.value.scanner && currentScan(command.ticket)) {
                val update = command.ticket.owner.client.scan(command.generation, command.bytes)
                if (!currentScan(command.ticket)) { update.frames.forEach { it.fill(0) }; refresh(); return }
                synchronized(lifecycleLock) {
                    if (currentScan(command.ticket)) mutableState.update { it.copy(scanned = update.received.toInt(), scanTotal = update.total.toInt()) }
                }
                if (update.frames.isNotEmpty() || update.complete) {
                    showFrames(update.frames, if (update.complete) "Local optical confirmation saved. The peer must finish confirmation before chat becomes ready."
                        else "Reply saved. Display it to the original displayer, then scan their final confirmation.", scan = command.ticket)
                } else refresh()
            }
            is Command.ScanReset -> if (command.epoch == scanEpoch.get() && command.ticket.owner === handle && mutableState.value.scanTicket === command.ticket && mutableState.value.scanner) { client().resetScanner(); mutableState.update { it.copy(scanner = false, scanTicket = null, scanned = 0, scanTotal = 0, notice = "Partial scan cleared. Durable pairing state was kept.") } }
            Command.Redisplay -> if (foreground.get()) { stopForPairing(); showFrames(client().pairingFrames(), "Saved exchange. Keep it private; never photograph, share or upload it.", actions = actions) }
            Command.Delete -> {
                stopForPairing(); client().deleteRelationship()
                mutableState.update { it.copy(frames = emptyList(), messages = emptyList(), scanner = false, privacyEpoch = it.privacyEpoch + 1) }
                refresh("Relationship retired on this phone. This is not remote revocation or guaranteed flash erasure.")
            }
            Command.NewAfterDeletion -> {
                check(client().status().phase == "deleted") { "Deletion must be durable first" }
                stopForPairing(); handle?.close(); handle = null
                handle = checkNotNull(repository).createAfterDeletion { NativeClientHandle.open(it) }
                checkNotNull(handle).setUsername(username)
                mutableState.update { it.copy(frames = emptyList(), messages = emptyList(), privacyEpoch = it.privacyEpoch + 1) }
                refresh("New empty relationship store created explicitly. Pair privately to continue.")
            }
        }
    }

    private fun applyUpdate(connection: Connection, update: NetworkUpdate) {
        for (packet in update.outbound) if (!isCurrent(connection) || !connection.transport.send(packet)) { closeConnection(connection); return }
        if (update.peerReady) failures = 0
        mutableState.update {
            it.copy(messages = if (foreground.get() && isCurrent(connection))
                (it.messages + update.received.map { text -> ChatLine(text, false) }).takeLast(100) else emptyList())
        }
        refresh()
    }
    private fun refresh(notice: String? = null) {
        val status = client().status()
        if (mutableState.value.phase != status.phase) actionEpoch.incrementAndGet()
        val owner = checkNotNull(handle)
        if (actionTicket?.owner !== owner || actionTicket?.epoch != actionEpoch.get()) actionTicket = ActionTicket(actionEpoch.get(), owner)
        mutableState.update {
            val connection = active.get()
            val ready = foreground.get() && connection?.live?.get() == true && connection.generation.get() == status.networkGeneration && status.peerReady
            it.copy(initialized = true, phase = status.phase,
                username = if (foreground.get()) username else "",
                peerName = if (foreground.get()) status.peerName.ifBlank { "Peer" } else "Peer", role = status.role.toInt(), remaining = status.remaining,
                actions = if (foreground.get()) actionTicket else null,
                needsPeerConfirmation = status.needsPeerConfirmation,
                foreground = foreground.get(), peerReady = ready, busy = false,
                connection = if (ready) "Authenticated peer ready" else if (connection?.live?.get() == true) "Connecting / waiting for authenticated peer" else "Offline",
                notice = notice ?: if (!it.initialized) "Protected state opened. Use harmless test data until qualification is complete." else it.notice)
        }
    }
    private fun showFrames(frames: List<ByteArray>, notice: String, actions: ActionTicket? = null, scan: ScanTicket? = null) {
        val displayed = synchronized(lifecycleLock) {
            if (!foreground.get() || (actions != null && !valid(actions)) || (scan != null && !currentScan(scan))) false
            else {
                scanEpoch.incrementAndGet()
                mutableState.update { it.copy(frames = frames, scanner = false, scanTicket = null) }
                true
            }
        }
        if (!displayed) frames.forEach { it.fill(0) }
        refresh(if (displayed) notice else "Display cleared after a lifetime change. Redisplay saved state explicitly if needed.")
    }
    private fun stopForPairing(invalidateScanner: Boolean = true) {
        if (invalidateScanner) scanEpoch.incrementAndGet()
        wantConnection = false
        stopCurrentSocket()
        invalidateNative()
        mutableState.update { it.copy(peerReady = false, connection = "Offline", scanner = false, messages = emptyList(), privacyEpoch = it.privacyEpoch + 1) }
    }
    private fun invalidateNative() {
        nativeGeneration?.let { (owner, generation) -> owner.client.networkClosed(generation) }
        nativeGeneration = null
    }
    private fun maybeConnect() {
        val now = SystemClock.elapsedRealtime()
        if (!wantConnection || !foreground.get() || mutableState.value.fatal || client().status().phase != "confirmed" || active.get() != null || now < retryAt || now - lastStarted < 1_000) return
        if (BuildConfig.RELAY_ENDPOINT.isEmpty()) {
            wantConnection = false
            refresh("Networking disabled: no test relay endpoint was configured in this APK.")
            return
        }
        val address = RelayAddress.parse(BuildConfig.RELAY_ENDPOINT, BuildConfig.TEST_RELAY)
        val connection = Connection(sequence.incrementAndGet(), checkNotNull(handle))
        connection.transport = RelayTransport(address.endpoint, object : RelayTransport.Listener {
            override fun opened() { if (!commands.trySend(Command.Opened(connection)).isSuccess) closeConnection(connection) }
            override fun binary(bytes: ByteArray): Boolean {
                val generation = connection.generation.get() ?: return false
                return isCurrent(connection) && commands.trySend(Command.Binary(connection, generation, bytes)).isSuccess
            }
            override fun closed() {
                connection.live.set(false)
                notifyNativeClosed(connection)
                if (active.compareAndSet(connection, null)) mutableState.update { it.copy(peerReady = false, connection = "Offline") }
                commands.trySend(Command.Closed(connection, connection.generation.get()))
            }
        })
        val installed = synchronized(lifecycleLock) {
            foreground.get() && alive.get() && active.compareAndSet(null, connection)
        }
        if (!installed) { connection.transport.close(); return }
        lastStarted = now
        retryAt = now + 30_000
        refresh("Fresh authentication in progress. No offline queue or automatic message resend.")
        connection.transport.connect()
    }
    private fun stopCurrentSocket() { active.get()?.let { closeConnection(it) } }
    private fun notifyNativeClosed(connection: Connection) {
        // Exact native owner + generation. Latest FFI invalidates this atomically/nonblocking.
        connection.generation.get()?.let { generation ->
            try { connection.owner.client.networkClosed(generation) } catch (_: Exception) { /* Owner may already be destroyed. */ }
        }
    }
    private fun closeConnection(connection: Connection) {
        connection.live.set(false)
        notifyNativeClosed(connection)
        if (active.compareAndSet(connection, null)) mutableState.update { it.copy(peerReady = false, connection = "Offline") }
        connection.transport.close()
    }
    private fun rejected(command: Command) {
        if (command is Command.User) { if (valid(command.ticket)) rejected(command.operation); return }
        if (command is Command.Binary || command is Command.Opened || command == Command.Tick || command is Command.Send) {
            active.get()?.let { closeConnection(it) }
            invalidateNative()
        }
        try { refresh(if (command is Command.Scan) "Frame or exchange rejected. Durable state was not reset; continue or clear only the partial scan."
            else "Operation unavailable or rejected. Any consumed send remains spent; delivery is unconfirmed.") }
        catch (_: Exception) { fatalStorage() }
    }
    private fun fatalStorage() {
        actionEpoch.incrementAndGet()
        wantConnection = false
        stopCurrentSocket()
        mutableState.update { it.copy(username = "", peerName = "Peer", initialized = false, fatal = true, busy = false, peerReady = false, scanner = false, scanTicket = null, actions = null,
            frames = emptyList(), messages = emptyList(), phase = "failed", connection = "Disabled",
            notice = "Protected state or native client unavailable. No reset was performed. Close and reopen the app; do not clear data to recover pads.", privacyEpoch = it.privacyEpoch + 1) }
    }
    override fun onCleared() {
        synchronized(lifecycleLock) {
            alive.set(false)
            foreground.set(false)
            stopCurrentSocket()
        }
        commands.close()
        scope.cancel()
        super.onCleared()
    }
}
