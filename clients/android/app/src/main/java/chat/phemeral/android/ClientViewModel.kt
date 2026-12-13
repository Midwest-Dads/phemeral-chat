package chat.phemeral.android

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import java.util.concurrent.Executors
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

internal data class Directory(
    val rows: Map<String, ConversationSession?> = emptyMap(),
    val selected: ConversationSession? = null,
    val foreground: Boolean = false,
    val ready: Boolean = false,
    val canAdd: Boolean = false,
    val creating: Boolean = false,
    val failure: Boolean = false,
    val creationFailed: Boolean = false,
    val epoch: Long = 0,
)

/** Only the worker touches the catalog. The monitor guards short UI/lifecycle transitions, never disk I/O. */
class ClientViewModel(application: Application) : AndroidViewModel(application) {
    private val worker = Executors.newSingleThreadExecutor().asCoroutineDispatcher()
    private val scope = CoroutineScope(SupervisorJob() + worker)
    private lateinit var repository: ClientRepository<NativeClientHandle>
    private val directory = MutableStateFlow(Directory())
    internal val state = directory.asStateFlow()
    private var cleared = false

    init {
        scope.launch {
            try {
                repository = ClientRepository.open(getApplication())
                val rows = repository.ids.associateWith { session(it) }
                synchronized(this@ClientViewModel) {
                    val current = directory.value
                    rows.values.forEach { it?.setForeground(current.foreground) }
                    directory.value = current.copy(rows = rows, ready = true, canAdd = repository.canAdd)
                }
            } catch (_: Exception) { fail() }
            catch (_: LinkageError) { fail() }
        }
    }

    private fun session(id: String) = repository.handle(id)?.let { owner ->
        ConversationSession(id, owner, worker, { repository.profile(getApplication<Application>()) }) { retired ->
            try {
                repository.retire(id, owner)
                synchronized(this) {
                    val current = directory.value
                    directory.value = current.copy(rows = current.rows - id, canAdd = repository.canAdd,
                        selected = current.selected?.takeUnless { it === retired })
                }
            } catch (_: Exception) { fail() }
        }
    }

    // Installation-wide, even with zero chats. Do not retain a copy in each row.
    internal suspend fun username(epoch: Long, replacement: String? = null): String? = withContext(worker) {
        val current = directory.value
        if (!current.ready || !current.foreground || current.epoch != epoch || current.creating ||
            current.selected != null || (replacement != null && !validLabel(replacement))) return@withContext null
        try {
            repository.profile(getApplication<Application>(), replacement?.trim())
        } catch (_: Exception) { null }
    }

    @Synchronized internal fun newChat(epoch: Long) {
        val current = directory.value
        if (!current.foreground || current.epoch != epoch || current.selected != null ||
            current.creating || !current.canAdd || cleared) return
        directory.value = current.copy(creating = true, creationFailed = false)
        scope.launch {
            if (directory.value.failure || !directory.value.creating) return@launch
            try {
                val id = try { repository.add() } catch (failure: Exception) {
                    // A failed new store before catalog publication cannot invalidate its siblings.
                    if (!repository.canAdd) throw failure
                    synchronized(this@ClientViewModel) {
                        directory.value = directory.value.copy(creating = false, creationFailed = true)
                    }
                    return@launch
                }
                val next = checkNotNull(session(id))
                synchronized(this@ClientViewModel) {
                    val now = directory.value
                    next.setForeground(now.foreground)
                    val open = now.foreground && now.epoch == epoch
                    if (open) next.select(true)
                    directory.value = now.copy(rows = now.rows + (next.id to next), creating = false,
                        canAdd = repository.canAdd, selected = if (open) next else null, epoch = now.epoch + 1)
                }
            } catch (_: Exception) { fail() }
        }
    }

    @Synchronized internal fun navigate(from: ConversationSession?, to: ConversationSession?, epoch: Long) {
        val current = directory.value
        if (!current.foreground || current.epoch != epoch || current.creating || current.failure ||
            current.selected !== from || (to != null && current.rows[to.id] !== to)) return
        from?.select(false)
        to?.select(true)
        directory.value = current.copy(selected = to, epoch = epoch + 1)
    }

    @Synchronized internal fun setForeground(value: Boolean) {
        val current = directory.value
        current.rows.values.forEach { it?.setForeground(value) }
        directory.value = current.copy(foreground = value, selected = null, epoch = current.epoch + 1)
    }

    @Synchronized private fun fail() {
        val current = directory.value
        current.rows.values.forEach { it?.close() }
        directory.value = Directory(foreground = current.foreground, failure = true)
    }

    override fun onCleared() {
        synchronized(this) {
            cleared = true
            setForeground(false)
        }
        scope.launch {
            directory.value.rows.values.forEach { it?.close() }
            try { if (::repository.isInitialized) repository.close() } finally {
                scope.cancel()
                worker.close()
            }
        }
        super.onCleared()
    }
}
