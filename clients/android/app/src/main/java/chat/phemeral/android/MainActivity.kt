package chat.phemeral.android

import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.phemeral_ffi.coreVersion
import uniffi.phemeral_ffi.fixtureCapacity

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Defense in depth only: an external camera can still record the screen.
        window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        val store = ProtectedMarkerStore(applicationContext)
        setContent {
            MaterialTheme(colorScheme = darkColorScheme(
                primary = Color(0xFFB8F4D0), background = Color(0xFF101A19),
                surface = Color(0xFF1C2926), onSurface = Color(0xFFE5EEE8)
            )) { PhemeralScreen(store) }
        }
    }
}

private data class Checks(val native: String, val storage: String, val healthy: Boolean)

private fun inspect(store: ProtectedMarkerStore, increment: Boolean): Checks = try {
    val capacity = fixtureCapacity()
    check(capacity.alice.toInt() == 2 && capacity.bob.toInt() == 1)
    val marker = store.inspect(increment)
    Checks("Rust ${coreVersion()} loaded · Alice ${capacity.alice} / Bob ${capacity.bob}",
        "Protected storage OK · checks ${marker.checks}", true)
} catch (_: Exception) {
    Checks("Checks incomplete", "Storage or native check failed. No reset was performed.", false)
} catch (_: LinkageError) {
    Checks("Native library unavailable", "This APK requires a supported arm64 device.", false)
}

@Composable
private fun PhemeralScreen(store: ProtectedMarkerStore) {
    var checks by remember { mutableStateOf(Checks("Checking Rust…", "Checking protected storage…", false)) }
    var busy by remember { mutableStateOf(true) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(Unit) {
        checks = withContext(Dispatchers.IO) { inspect(store, false) }
        busy = false
    }
    Column(
        Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)
            .padding(horizontal = 24.dp, vertical = 40.dp).verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(20.dp)
    ) {
        Text("PHEMERAL", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
        Text("Privacy starts\nin person.", style = MaterialTheme.typography.headlineLarge,
            color = MaterialTheme.colorScheme.onSurface)
        Text("Meet. Exchange. Keep it finite.", color = MaterialTheme.colorScheme.onSurfaceVariant)
        Card(colors = CardDefaults.cardColors(containerColor = Color(0xFF25352F))) {
            Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text("First Android build", style = MaterialTheme.typography.titleMedium)
                Text("Experimental shell — not a messenger yet. No pairing, camera, network access or real pad material.")
                Text("Use only harmless test data. The protocol has not had independent security review.")
            }
        }
        Text(if (checks.healthy) "2 sends remaining" else "Synthetic capacity check", style = MaterialTheme.typography.headlineSmall,
            color = MaterialTheme.colorScheme.primary)
        Text("Synthetic allocation from the shared Rust ledger, not a usable conversation.",
            color = MaterialTheme.colorScheme.onSurfaceVariant)
        Card(Modifier.fillMaxWidth()) {
            Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text("Foundation checks", style = MaterialTheme.typography.titleMedium)
                Text(checks.native)
                Text(checks.storage)
                Button(enabled = checks.healthy && !busy, onClick = {
                    busy = true
                    scope.launch {
                        checks = withContext(Dispatchers.IO) { inspect(store, true) }
                        busy = false
                    }
                }) { Text(if (busy) "Checking…" else "Check persistent storage") }
                Text("The check count should survive closing the app and installing an update. It contains no chat data.",
                    style = MaterialTheme.typography.bodySmall)
            }
        }
        Button(onClick = {}, enabled = false, modifier = Modifier.fillMaxWidth()) { Text("Pair nearby · coming next") }
        Spacer(Modifier.height(4.dp))
        Row { Text("Phemeral ${BuildConfig.VERSION_NAME} (${BuildConfig.VERSION_CODE}) · arm64 · Android 9+",
            style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant) }
    }
}
