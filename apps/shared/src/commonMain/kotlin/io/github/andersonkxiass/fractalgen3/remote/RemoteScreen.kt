package io.github.andersonkxiass.fractalgen3.remote

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp

@Composable
fun RemoteApp(c: RemoteController) {
    MaterialTheme(colorScheme = darkColorScheme()) {
        Surface(Modifier.fillMaxSize()) { RemoteScreen(c) }
    }
}

@Composable
fun RemoteScreen(c: RemoteController) {
    Column(Modifier.fillMaxSize().safeDrawingPadding().padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text("FM3 Remote", style = MaterialTheme.typography.headlineSmall)
        Text(c.status, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.secondary)

        if (!c.connected) {
            Button(onClick = c::connect, enabled = !c.busy) { Text("Connect") }
            return@Column
        }

        Card(Modifier.fillMaxWidth()) {
            Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                val cur = c.current
                Text(if (cur == null) "—" else "${cur.slot}  ${cur.name}", style = MaterialTheme.typography.titleMedium)
                Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    for (scene in 1..8) {
                        FilterChip(
                            selected = cur?.scene?.toInt() == scene,
                            onClick = { c.setScene(scene) },
                            enabled = !c.busy,
                            label = { Text("$scene") },
                        )
                    }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton(onClick = c::refresh, enabled = !c.busy) { Text("Refresh") }
                    OutlinedButton(onClick = c::pickForWrite, enabled = !c.busy) { Text("Write a .syx file") }
                }
            }
        }

        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            TextButton(onClick = { c.showBank(c.bankStart - BANK_SIZE) }, enabled = !c.busy) { Text("◀") }
            Text("Slots ${c.bankStart}–${c.bankStart + BANK_SIZE - 1}", style = MaterialTheme.typography.titleSmall)
            TextButton(onClick = { c.showBank(c.bankStart + BANK_SIZE) }, enabled = !c.busy) { Text("▶") }
        }

        LazyColumn(Modifier.fillMaxWidth()) {
            items(c.bank, key = { it.first }) { (slot, name) ->
                Row(
                    Modifier.fillMaxWidth().clickable(enabled = !c.busy) { c.load(slot) }.padding(vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text("$slot", fontFamily = FontFamily.Monospace, modifier = Modifier.padding(end = 12.dp))
                    Text(name, modifier = Modifier.weight(1f))
                    TextButton(onClick = { c.export(slot) }, enabled = !c.busy) { Text("Export") }
                }
                HorizontalDivider()
            }
        }
    }

    c.pendingWrite?.let { w ->
        val where = w.summary.targetSlot?.let { "slot $it" } ?: "the edit buffer (nothing is stored)"
        AlertDialog(
            onDismissRequest = c::cancelWrite,
            title = { Text("Write \"${w.summary.name}\"?") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text("Destination: $where")
                    w.slotHolds?.let { Text("That slot now holds: $it. It will be replaced.") }
                    Text("Blocks: ${w.summary.blocks.joinToString(", ")}")
                    if (!w.summary.crcValid) Text("Warning: the file's checksum is invalid.")
                }
            },
            confirmButton = { Button(onClick = c::confirmWrite) { Text("Write") } },
            dismissButton = { TextButton(onClick = c::cancelWrite) { Text("Cancel") } },
        )
    }
}
