package chat.phemeral.android

import android.Manifest
import android.content.pm.PackageManager
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.compose.BackHandler
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.clickable
import androidx.compose.material3.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.pulltorefresh.PullToRefreshDefaults
import androidx.compose.material3.pulltorefresh.pullToRefresh
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.lifecycle.ViewModelProvider
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import androidx.compose.runtime.rememberCoroutineScope

class MainActivity : ComponentActivity() {
    private lateinit var model: ClientViewModel
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        model = ViewModelProvider(this)[ClientViewModel::class.java]
        setContent {
            val colors = if (isSystemInDarkTheme()) darkColorScheme(
                primary = Color(0xFFADC6FF), onPrimary = Color(0xFF002E69), surface = Color(0xFF111318),
                surfaceContainer = Color(0xFF20232A), surfaceVariant = Color(0xFF353941)
            ) else lightColorScheme(
                primary = Color(0xFF245BC5), onPrimary = Color.White, surface = Color(0xFFFAFAFC),
                surfaceContainer = Color(0xFFEEF1F7), surfaceVariant = Color(0xFFE3E8F0)
            )
            MaterialTheme(colorScheme = colors) {
                val state by model.state.collectAsState()
                PhemeralScreen(state, model, window)
            }
        }
    }
    override fun onStart() { super.onStart(); model.setForeground(true) }
    override fun onStop() { model.setForeground(false); super.onStop() }
}

@Composable
private fun PhemeralScreen(directory: Directory, model: ClientViewModel, appWindow: android.view.Window) {
    val selected = directory.selected
    androidx.compose.runtime.key(directory.epoch, selected) {
        if (selected != null) {
            val state by selected.state.collectAsState()
            SessionScreen(state, selected, appWindow, directory.label(selected.id)) {
                model.navigate(selected, null, directory.epoch)
            }
        } else {
            var requested by remember { mutableStateOf(Page.HOME) }
            val page = when {
                !directory.foreground || !directory.ready -> Page.STATUS
                else -> requested
            }
            val capture = capturePolicy(page, appWindow)
            val back = { requested = if (page == Page.ABOUT) Page.SETTINGS else Page.HOME }
            BackHandler(enabled = page == Page.SETTINGS || page == Page.ABOUT, onBack = back)
            Surface(Modifier.fillMaxSize()) {
                Column(Modifier.systemBarsPadding().imePadding().verticalScroll(remember(page) { ScrollState(0) }).padding(20.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    if (page == Page.STATUS) {
                        Text(if (directory.failure) "Protected catalog unavailable. Reopen the app; do not clear data." else "Phemeral")
                    } else if (page == Page.SETTINGS) {
                        TextButton(onClick = back) { Text("Back to Chats") }
                        Text("Settings", style = MaterialTheme.typography.headlineMedium)
                        UsernameSetting(model, directory.epoch)
                        TextButton(onClick = { requested = Page.ABOUT }) { Text("About & safety") }
                    } else if (page == Page.ABOUT) {
                        TextButton(onClick = back) { Text("Back to Settings") }
                        SafetyInfo()
                    } else {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text("Chats", Modifier.weight(1f), style = MaterialTheme.typography.headlineMedium)
                            TextButton(enabled = !directory.creating, onClick = { requested = Page.SETTINGS }) { Text("Settings") }
                        }
                        Text(if (capture) "Demo · Screen capture enabled · Test data only" else "Experimental · Test data only")
                        Button(enabled = directory.canAdd && !directory.creating,
                            onClick = { model.newChat(directory.epoch) }, modifier = Modifier.fillMaxWidth()) {
                            Text(if (directory.creating) "Creating…" else "+ New chat")
                        }
                        if (directory.creationFailed) Text("Could not initialize a new chat. Existing chats were kept.")
                        if (!directory.canAdd) Text(if (directory.rows.size >= ConversationCatalog.LIMIT)
                            "Chat limit reached. Retire a chat to make room." else "Original pairing unavailable. No reset performed.")
                        if (directory.rows.isEmpty()) Text("Pair two phones in person to start chatting.")
                        directory.rows.forEach { (id, session) ->
                            androidx.compose.runtime.key(id) {
                                val label = directory.label(id)
                                if (session == null) Text("$label · Unavailable. Reopen the app; do not clear data.")
                                else {
                                    val row by session.state.collectAsState()
                                    ListItem(
                                        headlineContent = { Text(row.peerName, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                                        leadingContent = { PeerIcon() },
                                        supportingContent = { Text("$label · ${row.rowStatus()}") },
                                        trailingContent = { if (row.unread) Badge { Text("Unread") } },
                                        modifier = Modifier.clickable(enabled = row.initialized && !row.fatal && !directory.creating) {
                                            model.navigate(null, session, directory.epoch)
                                        })
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun UsernameSetting(model: ClientViewModel, epoch: Long) {
    val scope = rememberCoroutineScope()
    var saved by remember { mutableStateOf<String?>(null) }
    var draft by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(true) }
    var updated by remember { mutableStateOf(false) }
    LaunchedEffect(epoch) {
        saved = model.username(epoch)
        draft = saved.orEmpty()
        busy = false
    }
    if (saved == null) {
        Text(if (busy) "Loading username…" else "Username unavailable. Reopen Settings to check before pairing.")
        return
    }
    val valid = validLabel(draft)
    OutlinedTextField(value = draft, onValueChange = { if (it.length <= 96) { draft = it; updated = false } },
        modifier = Modifier.fillMaxWidth(), enabled = !busy, singleLine = true, isError = !valid,
        label = { Text("Username (optional)") }, keyboardOptions = KeyboardOptions(autoCorrectEnabled = false))
    Text("People you pair with will see this name. Changing it won’t update existing chats.")
    if (!valid) Text("Use up to 48 UTF-8 bytes without control characters.", color = MaterialTheme.colorScheme.error)
    Row {
        Button(enabled = !busy && valid && draft.trim() != saved, onClick = {
            busy = true
            scope.launch {
                saved = model.username(epoch, draft)
                draft = saved.orEmpty()
                updated = saved != null
                busy = false
            }
        }) { Text("Save") }
        TextButton(enabled = !busy && draft.isNotEmpty(), onClick = { draft = ""; updated = false }) { Text("Clear") }
    }
    if (updated) Text(if (draft.isEmpty()) "Username cleared." else "Username saved.")
}

@Composable
private fun capturePolicy(page: Page, appWindow: android.view.Window): Boolean {
    val capture = page.demoCaptureAllowed(BuildConfig.VERSION_NAME, BuildConfig.DEBUG)
    androidx.compose.runtime.DisposableEffect(appWindow, capture) {
        if (capture) appWindow.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
        else appWindow.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        onDispose { appWindow.addFlags(WindowManager.LayoutParams.FLAG_SECURE) }
    }
    return capture
}

@Composable
private fun SessionScreen(state: ClientUiState, model: ConversationSession, appWindow: android.view.Window,
                          label: String, home: () -> Unit) {
    val context = LocalContext.current
    var permissionDenied by remember { mutableStateOf(false) }
    var draft by remember(state.privacyEpoch) { mutableStateOf("") }
    var editingPeer by remember(state.privacyEpoch, state.actions) { mutableStateOf(false) }
    var confirmDelete by remember(state.privacyEpoch) { mutableStateOf<ActionTicket?>(null) }
    var pendingScan by remember(state.privacyEpoch) { mutableStateOf<ScanTicket?>(null) }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        permissionDenied = !granted
        val ticket = pendingScan
        pendingScan = null
        if (granted && ticket != null) model.startScanner(ticket)
    }
    val canOperate = state.initialized && !state.fatal && !state.busy && state.foreground && state.actions != null
    val startScan = {
        val ticket = model.scanTicket(state.actions)
        if (ticket != null) {
            if (ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) model.startScanner(ticket)
            else { pendingScan = ticket; permission.launch(Manifest.permission.CAMERA) }
        }
        Unit
    }
    var requested by remember(state.phase) { mutableStateOf(state.initialPage()) }
    val page = state.page(requested)
    capturePolicy(page, appWindow)
    androidx.compose.runtime.DisposableEffect(model, page) {
        model.readingChat(page == Page.CHAT)
        onDispose { model.readingChat(false) }
    }
    LaunchedEffect(page, state.actions) {
        if (page == Page.CHAT && state.mailbox && state.actions != null) model.pull(state.actions)
    }
    val confirmed = state.phase == "confirmed"
    val back: () -> Unit = {
        when (page) {
            Page.SCAN -> model.resetScanner(state.actions, state.scanTicket)
            Page.CODE -> { model.closeCode(state.frames); home() }
            Page.DETAILS -> requested = Page.CHAT
            Page.PAIR -> if (confirmed) requested = Page.DETAILS else home()
            else -> home()
        }
    }
    BackHandler(onBack = back)
    Surface(Modifier.fillMaxSize()) {
        Column(Modifier.systemBarsPadding().imePadding()) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = back) { Icon(painterResource(R.drawable.nav_back), "Back") }
                if (page == Page.CHAT) PeerIcon()
                Text(if (page == Page.CHAT) "$label · ${state.peerName}" else page.title,
                    Modifier.weight(1f).clickable(enabled = page == Page.CHAT && canOperate,
                        onClickLabel = "Rename on this phone") { editingPeer = true }.padding(8.dp), maxLines = 1, overflow = TextOverflow.Ellipsis,
                    style = MaterialTheme.typography.titleLarge)
                if (page == Page.CHAT) TextButton(onClick = { requested = Page.DETAILS }) { Text("Details") }
            }
            if (page == Page.CHAT) {
                Conversation(state, model, draft, { draft = it }, {
                    if (canOperate && state.canSend(draft) && model.send(state.actions, draft)) draft = ""
                }, { model.connect(state.actions) }, { model.disconnect(state.actions) }, { requested = Page.DETAILS })
            } else Column(Modifier.fillMaxWidth().verticalScroll(remember(page) { ScrollState(0) }).padding(20.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp)) {
                when (page) {
                    Page.STATUS -> Text(if (state.foreground) state.notice else "Phemeral")
                    Page.ABOUT, Page.SETTINGS -> Unit
                    Page.HOME -> TextButton(onClick = home) { Text("Back to Chats") }
                    Page.DETAILS -> {
                        PeerIcon()
                        Text(state.peerName, style = MaterialTheme.typography.titleLarge)
                        Text("$label · Names are not verified. ${state.remaining} sends left.")
                        TextButton(enabled = canOperate, onClick = { editingPeer = true }) { Text("Rename on this phone") }
                        Text(state.connection)
                        if (state.connection != "Offline") TextButton(onClick = { model.disconnect(state.actions) }) { Text("Disconnect") }
                        TextButton(onClick = { requested = Page.PAIR }) { Text("Manage in-person exchange") }
                    }
                    Page.PAIR -> {
                        if (confirmed) {
                            if (state.mailbox) Text("Check both mailboxes before replenishing. Start only when together: this pauses the old mailbox for 24 hours.")
                            Text("Starting a scan, showing a code or replenishing disconnects this chat and clears messages and drafts.")
                            Text(when {
                                state.needsPeerConfirmation -> "Finish the exchange on both phones and connect before replenishing."
                                state.role == 0 -> "Add sends in person. Unused sends are preserved and authorization rotates."
                                else -> "Ask the person who showed the first code to start replenishment. Scan their code here."
                            })
                        } else if (state.phase == "unpaired") Text("One phone shows a code. The other scans it.")
                        if (BuildConfig.TEST_RELAY && !confirmed) Text("New test pairs use a temporary mailbox. The relay sees timing and holds encrypted messages up to 24 hours.")
                        Text("Pair privately with the intended person. Recording codes can expose messages. Never photograph or share them.")
                    }
                    Page.CODE -> {
                        Text(when (state.phase) {
                            "display_offer" -> "1 of 3 · Show your code, then scan their reply."
                            "display_reply" -> "2 of 3 · Show your reply, then scan their final code."
                            else -> "3 of 3 · Keep this open until they scan the final code."
                        })
                        QrCarousel(state.frames)
                        if (confirmed) Button(onClick = { requested = Page.CHAT; model.closeCode(state.frames) }) { Text("Open chat") }
                    }
                    Page.SCAN -> {
                        Text(when (state.phase) {
                            "display_offer" -> "2 of 3 · Scan their reply"
                            "display_reply" -> "3 of 3 · Scan the final code"
                            else -> "1 of 3 · Scan their first code"
                        })
                        state.scanTicket?.let { ticket ->
                            CameraScanner(Modifier.fillMaxWidth().height(280.dp), ticket,
                                { model.scan(ticket, it) }, { model.cameraUnavailable(ticket) })
                        }
                        Text("${state.scanned} / ${state.scanTotal} frames")
                        OutlinedButton(onClick = back) { Text("Stop and clear partial scan") }
                    }
                    Page.CHAT -> Unit
                }
                if (page == Page.PAIR) {
                    if (state.canStartExchange) Allocation(confirmed, canOperate) { a, b -> model.begin(state.actions, a, b) }
                    if (state.phase == "display_offer" || state.phase == "display_reply" || (confirmed && state.role == 0)) {
                        TextButton(enabled = canOperate, onClick = { model.redisplay(state.actions) }) {
                            Text(if (confirmed) "Show final code again" else "Show saved code")
                        }
                    }
                }
                if (page == Page.PAIR || (page == Page.CODE && !confirmed)) {
                    OutlinedButton(enabled = canOperate, onClick = startScan, modifier = Modifier.fillMaxWidth()) {
                        Text(when (state.phase) {
                            "display_offer" -> "Scan their reply"
                            "display_reply" -> "Scan final code"
                            else -> "Scan a code"
                        })
                    }
                    if (permissionDenied) Text("Camera permission denied. Try again or allow camera access in Android settings.")
                }
                if (page == Page.DETAILS || page == Page.PAIR || page == Page.SCAN) {
                    Text(state.notice, style = MaterialTheme.typography.bodySmall)
                    if (page != Page.SCAN) TextButton(enabled = canOperate, onClick = { confirmDelete = state.actions }) {
                        Text("Retire relationship", color = MaterialTheme.colorScheme.error)
                    }
                }
            }
        }
    }
    if (editingPeer) {
        var value by remember { mutableStateOf(state.peerName) }
        val valid = validLabel(value)
        AlertDialog(onDismissRequest = { editingPeer = false },
            properties = androidx.compose.ui.window.DialogProperties(securePolicy = androidx.compose.ui.window.SecureFlagPolicy.SecureOn),
            title = { Text("Rename on this phone") },
            text = {
                Column {
                    OutlinedTextField(value, { if (it.length <= 96) value = it }, singleLine = true, isError = !valid,
                        label = { Text("Local nickname") },
                        keyboardOptions = KeyboardOptions(autoCorrectEnabled = false))
                    Text(if (!valid) "Use up to 48 UTF-8 bytes without control characters."
                        else "Only you see this change. Clear to restore the original name.")
                }
            },
            confirmButton = { TextButton(enabled = canOperate && valid, onClick = {
                if (model.renamePeer(state.actions, value)) editingPeer = false
            }) { Text("Save") } },
            dismissButton = { TextButton(onClick = { editingPeer = false }) { Text("Cancel") } })
    }
    confirmDelete?.let { ticket -> AlertDialog(onDismissRequest = { confirmDelete = null }, title = { Text("Retire this relationship?") },
        text = { Text("Stops only this chat on this phone and commits a tombstone. Pads cannot be recovered. This does not remotely revoke a stolen key or guarantee erasure from flash/snapshots.") },
        confirmButton = { TextButton(onClick = { confirmDelete = null; model.delete(ticket) }) { Text("Retire") } },
        dismissButton = { TextButton(onClick = { confirmDelete = null }) { Text("Cancel") } }) }
}


@Composable
private fun QrCarousel(frames: List<ByteArray>) {
    var index by remember(frames) { mutableIntStateOf(0) }
    var playing by remember(frames) { mutableStateOf(false) }
    LaunchedEffect(frames, playing) {
        while (playing) { delay(450); index = (index + 1) % frames.size }
    }
    val text = remember(frames, index) { OpticalEnvelope.encode(frames[index]) }
    val bitmap = remember(text) { QrBitmap.render(text) }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text("PRIVATE EXCHANGE · frame ${index + 1} / ${frames.size}", color = MaterialTheme.colorScheme.primary)
        Image(bitmap.asImageBitmap(), contentDescription = "Private optical exchange frame ${index + 1} of ${frames.size}. Do not record.",
            modifier = Modifier.fillMaxWidth().aspectRatio(1f).background(Color.White), filterQuality = FilterQuality.None)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            TextButton(onClick = { playing = false; index = (index + frames.size - 1) % frames.size }) { Text("Previous") }
            Button(onClick = { playing = !playing }) { Text(if (playing) "Pause" else "Cycle frames") }
            TextButton(onClick = { playing = false; index = (index + 1) % frames.size }) { Text("Next") }
        }
        Text("No sharing or gallery export. Repeated frames are expected; the scanner assembles and verifies them.", color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
private fun PeerIcon() {
    Image(painterResource(R.drawable.peer), contentDescription = null, modifier = Modifier.size(40.dp))
}

@Composable
private fun SafetyInfo() {
    Text("Experimental · Use harmless test data only. Not independently security reviewed or physically qualified.")
    Text("Recording codes can expose messages. Screen-capture protection cannot stop an external camera.")
    Text("No accounts or cloud recovery. Test mailboxes hold encrypted messages for up to 24 hours. Unread messages stay encrypted on this phone until displayed. No protection against a compromised phone or privileged valid-snapshot rollback.")
    Text(when {
        BuildConfig.RELAY_ENDPOINT.isEmpty() -> "Networking disabled · no test relay configured"
        BuildConfig.TEST_RELAY -> "Test relay · production service blocked"
        else -> "Explicit production-origin configuration · not a qualification approval"
    })
    Text("Phemeral ${BuildConfig.VERSION_NAME} (${BuildConfig.VERSION_CODE}) · Android 9+ · arm64")
}

@Composable
private fun Allocation(replenish: Boolean, enabled: Boolean, begin: (Int, Int) -> Unit) {
    var first by remember { mutableStateOf("5") }
    var second by remember { mutableStateOf("5") }
    val a = first.toIntOrNull() ?: 0
    val b = second.toIntOrNull() ?: 0
    val valid = validAllocation(a, b)
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        val numeric = KeyboardOptions(keyboardType = KeyboardType.Number)
        OutlinedTextField(first, { if (it.length <= 3 && it.all(Char::isDigit)) first = it }, Modifier.weight(1f),
            label = { Text("Your sends") }, singleLine = true, keyboardOptions = numeric)
        OutlinedTextField(second, { if (it.length <= 3 && it.all(Char::isDigit)) second = it }, Modifier.weight(1f),
            label = { Text("Their sends") }, singleLine = true, keyboardOptions = numeric)
    }
    if (!valid) Text("1–399 each, up to 400 combined", color = MaterialTheme.colorScheme.error)
    Button(enabled = enabled && valid, onClick = { begin(a, b) }, modifier = Modifier.fillMaxWidth()) {
        Text(if (replenish) "Replenish in person" else "Show a code")
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Conversation(
    state: ClientUiState, model: ConversationSession, draft: String, change: (String) -> Unit, send: () -> Unit,
    connect: () -> Unit, disconnect: () -> Unit, details: () -> Unit
) {
    val online = state.connection != "Offline"
    val enabled = state.actions != null && !state.busy
    val network = BuildConfig.RELAY_ENDPOINT.isNotEmpty()
    val remaining = state.remaining
    Column(Modifier.fillMaxSize().padding(horizontal = 12.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(if (!network) "Networking disabled · no relay configured" else state.connection,
                Modifier.weight(1f), style = MaterialTheme.typography.bodySmall)
            if (network) TextButton(enabled = enabled, onClick = if (online) disconnect else connect) {
                Text(if (online) "Disconnect" else "Connect")
            }
        }
        val list = rememberLazyListState()
        val pull = rememberPullToRefreshState()
        if (state.mailbox) {
            Text(state.notice, style = MaterialTheme.typography.bodySmall)
            LaunchedEffect(state.actions, state.messages) {
                snapshotFlow { list.layoutInfo.visibleItemsInfo.map { it.key }.toSet() }.collect { visible ->
                    val ids = state.messages.filter { it.key in visible }.mapNotNull { it.mailId }
                    if (ids.isNotEmpty()) model.viewed(state.actions, ids)
                }
            }
        }
        Box(Modifier.weight(1f).fillMaxWidth().pullToRefresh(
            isRefreshing = state.refreshing, state = pull,
            enabled = network && state.canPull(list.canScrollForward),
            onRefresh = { model.pull(state.actions) }
        )) {
            LazyColumn(Modifier.fillMaxSize(), state = list, reverseLayout = true,
                verticalArrangement = Arrangement.spacedBy(10.dp, Alignment.Bottom)) {
                items(state.messages.asReversed(), key = { it.key }) { line ->
                    val colors = MaterialTheme.colorScheme
                    Column(Modifier.fillMaxWidth(), horizontalAlignment = if (line.outgoing) Alignment.End else Alignment.Start) {
                        Text(if (line.outgoing) "You" else state.peerName, maxLines = 1,
                            overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.labelMedium)
                        Surface(shape = MaterialTheme.shapes.large,
                            color = if (line.outgoing) colors.primary else colors.surfaceVariant,
                            contentColor = if (line.outgoing) colors.onPrimary else colors.onSurfaceVariant) {
                            Text(line.text, Modifier.widthIn(max = 300.dp).padding(horizontal = 16.dp, vertical = 10.dp))
                        }
                        Text(if (line.queued) "Queued" else if (line.outgoing) "Delivery unconfirmed" else "Authenticated incoming message",
                            style = MaterialTheme.typography.labelSmall)
                    }
                }
                item {
                    Text(if (state.mailbox) "Pull down to check mail. Queued messages expire after 24 hours. No automatic resend or refund."
                        else "Messages clear when the app backgrounds. No offline queue, automatic resend or spent-send refund.",
                        style = MaterialTheme.typography.bodySmall)
                    if (state.needsPeerConfirmation || (!state.mailbox && !state.peerReady)) Text("Connect both phones to finish authentication.")
                    if (!state.mailbox) Text(state.notice, style = MaterialTheme.typography.bodySmall)
                }
            }
            if (state.mailbox) PullToRefreshDefaults.Indicator(
                modifier = Modifier.align(Alignment.TopCenter), state = pull, isRefreshing = state.refreshing)
        }
        if (remaining == 0uL) {
            TextButton(onClick = details) { Text("No sends left · Meet in person to replenish") }
        } else {
            val bytes = draft.toByteArray(Charsets.UTF_8).size
            Text("$remaining sends left · $bytes/126 bytes", style = MaterialTheme.typography.labelMedium)
            Row(verticalAlignment = Alignment.CenterVertically) {
                OutlinedTextField(value = draft, onValueChange = {
                    if (it.toByteArray(Charsets.UTF_8).size <= 126) change(it)
                }, modifier = Modifier.weight(1f), placeholder = { Text("Message") },
                    enabled = enabled && (state.peerReady || state.mailbox), maxLines = 3, shape = MaterialTheme.shapes.extraLarge,
                    keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Password, imeAction = ImeAction.Send),
                    keyboardActions = KeyboardActions(onSend = { send() }))
                Button(enabled = enabled && state.canSend(draft), onClick = send) { Text("Send") }
            }
        }
    }
}
