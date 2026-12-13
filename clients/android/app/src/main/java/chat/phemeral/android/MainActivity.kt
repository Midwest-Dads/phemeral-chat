package chat.phemeral.android

import android.Manifest
import android.content.pm.PackageManager
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.darkColorScheme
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

class MainActivity : ComponentActivity() {
    private lateinit var model: ClientViewModel
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Only the 0.0.3 demo release permits screen recording.
        if (BuildConfig.DEBUG || BuildConfig.VERSION_NAME != "0.0.3") {
            window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        }
        model = ViewModelProvider(this)[ClientViewModel::class.java]
        setContent {
            MaterialTheme(colorScheme = darkColorScheme(primary = Color(0xFFB8F4D0), background = Color(0xFF101A19),
                surface = Color(0xFF1C2926), onSurface = Color(0xFFE5EEE8))) {
                val state by model.state.collectAsState()
                PhemeralScreen(state, model)
            }
        }
    }
    override fun onStart() { super.onStart(); model.setForeground(true) }
    override fun onStop() { model.setForeground(false); super.onStop() }
}

@Composable
private fun PhemeralScreen(state: ClientUiState, model: ClientViewModel) {
    val context = LocalContext.current
    var permissionDenied by remember { mutableStateOf(false) }
    var draft by remember(state.privacyEpoch) { mutableStateOf("") }
    var aliceCount by remember { mutableStateOf("5") }
    var bobCount by remember { mutableStateOf("5") }
    var editingPeer by remember(state.privacyEpoch, state.actions) { mutableStateOf<Boolean?>(null) }
    var confirmDelete by remember(state.privacyEpoch) { mutableStateOf<ActionTicket?>(null) }
    var confirmNew by remember(state.privacyEpoch) { mutableStateOf<ActionTicket?>(null) }
    var pendingScan by remember(state.privacyEpoch) { mutableStateOf<ScanTicket?>(null) }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        permissionDenied = !granted
        val ticket = pendingScan
        pendingScan = null
        if (granted && ticket != null) model.startScanner(ticket)
    }
    val sendEnabled = state.foreground && state.peerReady && !state.busy && state.remaining > 0u && draft.isNotEmpty()
    val canOperate = state.initialized && !state.fatal && !state.busy && state.foreground && state.actions != null
    val startScan = {
        val ticket = model.scanTicket(state.actions)
        if (ticket != null) {
            if (ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) model.startScanner(ticket)
            else { pendingScan = ticket; permission.launch(Manifest.permission.CAMERA) }
        }
        Unit
    }
    val submit = { if (sendEnabled && model.send(state.actions, draft)) draft = ""; Unit }

    LazyColumn(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).systemBarsPadding().imePadding().padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp)) {
        item {
            Text("PHEMERAL", color = MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.labelLarge)
            if (state.phase == "confirmed") {
                TextButton(enabled = canOperate, onClick = { editingPeer = true }) {
                    Text(state.peerName, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                        style = MaterialTheme.typography.headlineMedium)
                }
                Text("Tap to rename on this phone · Names are not verified", style = MaterialTheme.typography.labelMedium)
            } else Text("Privacy starts in person.", color = MaterialTheme.colorScheme.onSurface, style = MaterialTheme.typography.headlineMedium)
        }
        item {
            Card(Modifier.fillMaxWidth()) {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("Application review candidate", style = MaterialTheme.typography.titleMedium)
                    Text("Not independently security reviewed or physically qualified. Use harmless test data only.")
                    Text("Pair privately with the intended person. Recording the pad QR exchange can expose messages. Screen-capture protection cannot stop an external camera.")
                    Text("No accounts, cloud recovery, offline queue or saved message history. No protection against a compromised phone or privileged valid-snapshot rollback.")
                    Text(if (BuildConfig.RELAY_ENDPOINT.isEmpty()) "Networking disabled · no test relay configured" else if (BuildConfig.TEST_RELAY) "Test relay configuration · production service blocked" else "Explicit production-origin configuration · not a qualification approval",
                        style = MaterialTheme.typography.labelMedium)
                }
            }
        }
        item {
            Text(phaseTitle(state), color = MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.titleLarge)
            Text(state.connection, color = MaterialTheme.colorScheme.onSurface)
            Text(state.notice, color = MaterialTheme.colorScheme.onSurfaceVariant)
            if (state.initialized) Text("${state.remaining} sends remaining", color = MaterialTheme.colorScheme.primary)
            if (state.phase == "confirmed" && state.remaining == 0uL) Text("Send capacity exhausted. No encryption fallback. Meet in person to replenish.", color = MaterialTheme.colorScheme.onSurface)
        }
        if (canOperate && state.phase != "deleted") {
            if (state.phase == "unpaired" || state.phase == "confirmed") item {
                OutlinedTextField(value = state.username, onValueChange = {}, readOnly = true, singleLine = true,
                    label = { Text("My username (optional)") }, modifier = Modifier.fillMaxWidth(),
                    trailingIcon = { TextButton(enabled = !state.scanner, onClick = { editingPeer = false }) { Text("Edit") } })
                Text(if (state.phase == "unpaired") "Shared with the other phone when you pair." else "Changes apply to future pairings only.")
                if (state.profileUnavailable) Text("Profile storage unavailable. Check the name shown before pairing.", color = MaterialTheme.colorScheme.error)
            }
            item {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(onClick = startScan) { Text("Scan nearby exchange") }
                }
                if (permissionDenied) Text("Camera permission denied. Enable it in Android settings or request again. No gallery or upload fallback.")
            }
            if (state.phase == "confirmed" && state.needsPeerConfirmation) item {
                Text("Finish this exchange before replenishing. Redisplay the final if needed, then connect both phones for fresh authenticated peer confirmation.",
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (state.phase == "unpaired" || (state.role == 0 && state.phase == "confirmed" && !state.needsPeerConfirmation)) item {
                Card {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(if (state.phase == "unpaired") "Start as original displayer" else "Replenish in person + rotate authorization")
                        Text("Only the original displayer starts replenishment. Existing unused allocations are preserved. Both phones must complete the new private exchange.")
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            OutlinedTextField(aliceCount, { if (it.length <= 3 && it.all(Char::isDigit)) aliceCount = it }, Modifier.weight(1f),
                                label = { Text("Displayer sends") }, singleLine = true, keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number))
                            OutlinedTextField(bobCount, { if (it.length <= 3 && it.all(Char::isDigit)) bobCount = it }, Modifier.weight(1f),
                                label = { Text("Peer sends") }, singleLine = true, keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number))
                        }
                        val alice = aliceCount.toIntOrNull() ?: 0
                        val bob = bobCount.toIntOrNull() ?: 0
                        Button(enabled = alice in 1..399 && bob in 1..399 && alice + bob <= 400,
                            onClick = { model.begin(state.actions, alice, bob) }) { Text("Create private optical offer") }
                    }
                }
            }
            if (state.phase == "display_offer" || state.phase == "display_reply" || (state.phase == "confirmed" && state.role == 0)) item {
                Button(onClick = { model.redisplay(state.actions) }) { Text(if (state.phase == "confirmed") "Redisplay saved final confirmation" else "Redisplay saved exchange") }
            }
        }
        if (state.scanner && state.foreground && !state.fatal) item {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                state.scanTicket?.let { ticket ->
                    CameraScanner(Modifier.fillMaxWidth().height(280.dp), ticket, { model.scan(ticket, it) }, { model.cameraUnavailable(ticket) })
                }
                Text("Scan progress: ${state.scanned} / ${state.scanTotal}", color = MaterialTheme.colorScheme.onSurface)
                TextButton(onClick = { model.resetScanner(state.actions, state.scanTicket) }) { Text("Stop / clear partial scan only") }
            }
        }
        if (state.frames.isNotEmpty() && state.foreground && !state.fatal) item { QrCarousel(state.frames) }
        if (state.phase == "confirmed" && !state.fatal) {
            item {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(enabled = canOperate && BuildConfig.RELAY_ENDPOINT.isNotEmpty() && state.connection == "Offline", onClick = { model.connect(state.actions) }) { Text("Connect securely") }
                    TextButton(enabled = canOperate, onClick = { model.disconnect(state.actions) }) { Text("Disconnect") }
                }
                Text("Only fresh authenticated peer readiness enables sending. Relay presence is not identity or delivery proof.", color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            item {
                OutlinedTextField(value = draft, onValueChange = { if (it.toByteArray(Charsets.UTF_8).size <= 126) draft = it },
                    modifier = Modifier.fillMaxWidth(), label = { Text("Message · ${draft.toByteArray(Charsets.UTF_8).size}/126 bytes") },
                    enabled = canOperate && state.peerReady && state.remaining > 0u,
                    keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Password, imeAction = ImeAction.Send),
                    keyboardActions = KeyboardActions(onSend = { submit() }))
                Button(enabled = sendEnabled, onClick = submit) { Text("Use one slot · delivery unconfirmed") }
                Text("Messages stay in memory only and disappear when this screen backgrounds. No automatic retry or spent-slot refund.", color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        items(state.messages) { line ->
            Card(Modifier.fillMaxWidth()) {
                Column(Modifier.padding(12.dp)) {
                    Text(if (line.outgoing) "You" else state.peerName, maxLines = 1, style = MaterialTheme.typography.titleSmall)
                    Text(if (line.outgoing) "Delivery unconfirmed" else "Authenticated incoming message", style = MaterialTheme.typography.labelMedium)
                    Text(line.text)
                }
            }
        }
        if (canOperate && state.phase != "deleted") item {
            TextButton(onClick = { confirmDelete = state.actions }) { Text("Delete / retire this relationship") }
        }
        if (canOperate && state.phase == "deleted") item {
            Text("The relay has no persistent revocation database. Tell the other person to retire the old relationship too. Suspected compromise requires trusted phones and in-person re-pairing.", color = MaterialTheme.colorScheme.onSurface)
            Button(onClick = { confirmNew = state.actions }) { Text("Create a new empty relationship") }
        }
        item { Text("Phemeral ${BuildConfig.VERSION_NAME} (${BuildConfig.VERSION_CODE}) · Android 9+ · arm64", style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant) }
    }
    editingPeer?.let { peer ->
        var value by remember(peer) { mutableStateOf(if (peer) state.peerName else state.username) }
        val valid = validLabel(value)
        AlertDialog(onDismissRequest = { editingPeer = null },
            title = { Text(if (peer) "Rename on this phone" else "My username") },
            text = {
                Column {
                    OutlinedTextField(value, { if (it.length <= 96) value = it }, singleLine = true, isError = !valid,
                        label = { Text(if (peer) "Local nickname" else "My username (optional)") },
                        keyboardOptions = KeyboardOptions(autoCorrectEnabled = false))
                    Text(if (!valid) "Use up to 48 UTF-8 bytes without control characters."
                        else if (peer) "Only you see this change. Clear to restore the original name."
                        else "Shared when you pair. Reusing a name can make you recognizable.")
                }
            },
            confirmButton = { TextButton(enabled = canOperate && valid, onClick = {
                if (model.saveName(state.actions, peer, value)) editingPeer = null
            }) { Text("Save") } },
            dismissButton = { TextButton(onClick = { editingPeer = null }) { Text("Cancel") } })
    }
    confirmDelete?.let { ticket -> AlertDialog(onDismissRequest = { confirmDelete = null }, title = { Text("Retire this relationship?") },
        text = { Text("Stops this phone's sessions and commits a tombstone. Pads cannot be recovered. This does not remotely revoke a stolen key or guarantee erasure from flash/snapshots.") },
        confirmButton = { TextButton(onClick = { confirmDelete = null; model.delete(ticket) }) { Text("Retire") } },
        dismissButton = { TextButton(onClick = { confirmDelete = null }) { Text("Cancel") } }) }
    confirmNew?.let { ticket -> AlertDialog(onDismissRequest = { confirmNew = null }, title = { Text("Start a different relationship?") },
        text = { Text("Creates a fresh protected store and keys after the old tombstone. No old slots are restored or reused. Pair privately again; the other phone must also retire its old relationship.") },
        confirmButton = { TextButton(onClick = { confirmNew = null; model.newAfterDeletion(ticket) }) { Text("Create new") } },
        dismissButton = { TextButton(onClick = { confirmNew = null }) { Text("Cancel") } }) }
}

private fun phaseTitle(state: ClientUiState): String = when (state.phase) {
    "opening" -> "Opening protected state"
    "unpaired" -> "Not paired"
    "display_offer" -> "Pairing pending · offer saved"
    "display_reply" -> "Pairing pending · reply saved"
    "confirmed" -> if (state.peerReady) "Confirmed · authenticated peer ready" else "Locally confirmed · sending unavailable"
    "deleted" -> "Relationship retired"
    else -> "Unavailable · no automatic reset"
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
