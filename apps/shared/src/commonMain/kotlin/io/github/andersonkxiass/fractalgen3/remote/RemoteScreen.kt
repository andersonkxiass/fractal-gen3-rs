package io.github.andersonkxiass.fractalgen3.remote

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.andersonkxiass.fractalgen3.remote.design.AmberDisplay
import io.github.andersonkxiass.fractalgen3.remote.design.Centered
import io.github.andersonkxiass.fractalgen3.remote.design.EngravedFrame
import io.github.andersonkxiass.fractalgen3.remote.design.Hint
import io.github.andersonkxiass.fractalgen3.remote.design.KeyButton
import io.github.andersonkxiass.fractalgen3.remote.design.Knob
import io.github.andersonkxiass.fractalgen3.remote.design.Lamp
import io.github.andersonkxiass.fractalgen3.remote.design.Palette
import io.github.andersonkxiass.fractalgen3.remote.design.PanelDialog
import io.github.andersonkxiass.fractalgen3.remote.design.Printed
import io.github.andersonkxiass.fractalgen3.remote.design.PrintedButton
import io.github.andersonkxiass.fractalgen3.remote.design.RemoteTheme
import io.github.andersonkxiass.fractalgen3.remote.design.Rocker
import io.github.andersonkxiass.fractalgen3.remote.design.Selector
import io.github.andersonkxiass.fractalgen3.remote.design.faceplate
import io.github.andersonkxiass.fractalgen3.remote.design.recessed
import io.github.andersonkxiass.fractalgen3.remote.design.well

/** Wide enough for two frames side by side. */
private val WIDE = 760.dp

/** The places of the screen, in the order a player needs them. */
enum class Page(val title: String) { PLAY("Play"), TONE("Tone"), SCENES("Scenes") }

/** What the screen shows over itself: the occasional jobs. */
private sealed interface Panel {
    data object Presets : Panel
    data class Rename(val scene: Int) : Panel
    data object ConfirmDiscard : Panel
}

/** @param labelFont the condensed face for printed labels; platform code, so it is passed in. */
@Composable
fun RemoteApp(c: RemoteController, labelFont: FontFamily = FontFamily.Default, start: Page = Page.PLAY) {
    RemoteTheme(labelFont) { RemoteScreen(c, start) }
}

/**
 * One preset at a time, read top to bottom as the choices depend on each other: the
 * preset, then the scene, then what to change in that scene. Saving sits with the
 * preset, since that is what it stores.
 */
@Composable
fun RemoteScreen(c: RemoteController, start: Page = Page.PLAY) {
    var page by remember { mutableStateOf(start) }
    var panel by remember { mutableStateOf<Panel?>(null) }
    BoxWithConstraints(Modifier.fillMaxSize().faceplate()) {
        val wide = maxWidth >= WIDE
        Column(
            Modifier.fillMaxSize().safeDrawingPadding().verticalScroll(rememberScrollState()).padding(if (wide) 22.dp else 14.dp),
        ) {
            Centered(980.dp) {
                TopBar(c)
                if (!c.connected) {
                    NotConnected(c)
                    return@Centered
                }
                PresetPanel(c, onPresets = { panel = Panel.Presets }, onDiscard = { panel = Panel.ConfirmDiscard })
                SceneStrip(c, wide)
                Selector(Page.entries, page, { it.title }, { page = it })
                when (page) {
                    Page.PLAY -> PlayPage(c, wide)
                    Page.TONE -> TonePage(c, wide)
                    Page.SCENES -> ScenesPage(c, onRename = { panel = Panel.Rename(it) }, onDiscard = { panel = Panel.ConfirmDiscard })
                }
            }
        }
    }
    when (val p = panel) {
        Panel.Presets -> PresetsDialog(c) { panel = null }
        is Panel.Rename -> RenameDialog(c, p.scene) { panel = null }
        Panel.ConfirmDiscard -> DiscardDialog(c) { panel = null }
        null -> Unit
    }
    ConfirmDialogs(c)
}

// ── always there ───────────────────────────────────────────────────────

@Composable
private fun TopBar(c: RemoteController) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Printed("FM3 Remote", size = 26.sp, color = Palette.text)
        Spacer(Modifier.weight(1f))
        val (text, color) = when {
            !c.connected -> "No unit" to Palette.bad
            c.busy -> "Working" to Palette.warn
            else -> "Connected" to Palette.good
        }
        Lamp(color)
        Printed(text, size = 16.sp, color = color)
    }
    StatusLine(c)
}

/** What just happened, in a sentence. Problems stay until dismissed; the rest is quiet. */
@Composable
private fun StatusLine(c: RemoteController) {
    val problem = c.statusKind == StatusKind.PROBLEM
    Row(
        Modifier
            .fillMaxWidth()
            .then(if (problem) Modifier.well(8.dp) else Modifier)
            .padding(horizontal = if (problem) 14.dp else 2.dp, vertical = if (problem) 8.dp else 0.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        if (problem) Lamp(Palette.bad)
        Text(
            c.status,
            style = MaterialTheme.typography.bodySmall,
            color = when (c.statusKind) {
                StatusKind.PROBLEM -> Palette.text
                StatusKind.WORKING -> Palette.warn
                else -> Palette.textDim
            },
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        if (problem) PrintedButton("OK", Palette.textDim, c::dismissStatus)
    }
}

@Composable
private fun NotConnected(c: RemoteController) {
    AmberDisplay("No unit", "Plug the FM3 in over USB and close other editors", light = 0f, alarm = false)
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.Center) {
        KeyButton("Connect", c::connect, enabled = !c.busy)
    }
}

/** The preset: what is playing, where to pick another, and whether changes are kept. */
@Composable
private fun PresetPanel(c: RemoteController, onPresets: () -> Unit, onDiscard: () -> Unit) {
    val cur = c.current
    Column(Modifier.fillMaxWidth().recessed().padding(12.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Box(Modifier.clickable(enabled = !c.busy, role = Role.Button, onClick = onPresets)) {
            AmberDisplay(title = cur?.name ?: "—", detail = cur?.let { "Slot ${it.slot}" }, light = 1f, alarm = false)
        }
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            KeyButton("Presets", onPresets, enabled = !c.busy, color = Palette.text)
            Spacer(Modifier.weight(1f))
            Lamp(Palette.lamp, lit = c.unsaved)
            Printed(if (c.unsaved) "Not saved" else "Saved", size = 16.sp, color = if (c.unsaved) Palette.lamp else Palette.textDim)
            PrintedButton("Discard", Palette.textDim, onDiscard, enabled = c.unsaved && !c.busy)
            KeyButton("Save", c::save, enabled = c.unsaved && !c.busy)
        }
    }
}

/** The scene chooses what everything below changes, so it sits right above. */
@Composable
private fun SceneStrip(c: RemoteController, wide: Boolean) {
    val current = c.current?.scene?.toInt()
    val rows = if (wide) listOf(1..8) else listOf(1..4, 5..8)
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        for (range in rows) {
            Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                for (n in range) {
                    SceneButton(n, c.sceneNames.getOrNull(n - 1).orEmpty(), n == current, !c.busy, Modifier.weight(1f).fillMaxHeight()) {
                        c.setScene(n)
                    }
                }
            }
        }
    }
}

@Composable
private fun SceneButton(n: Int, name: String, selected: Boolean, enabled: Boolean, modifier: Modifier, onClick: () -> Unit) {
    Column(
        modifier
            .then(if (selected) Modifier.recessed(8.dp) else Modifier.well(8.dp))
            .clickable(enabled = enabled && !selected, role = Role.RadioButton, onClick = onClick)
            .padding(horizontal = 8.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Lamp(Palette.lamp, lit = selected, diameter = 8.dp)
            Printed("$n", size = 16.sp, color = if (selected) Palette.lamp else Palette.textDim)
        }
        Text(
            name.ifBlank { "Scene $n" },
            style = MaterialTheme.typography.bodySmall,
            color = if (selected) Palette.text else Palette.textDim,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** A frame inside a recess: the big modules. */
@Composable
private fun Module(title: String, modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    Box(modifier.fillMaxWidth().recessed().padding(14.dp)) {
        EngravedFrame(title, Modifier.fillMaxHeight(), content = content)
    }
}

private fun sceneTitle(c: RemoteController): String {
    val n = c.current?.scene?.toInt() ?: 1
    return c.sceneNames.getOrNull(n - 1)?.ifBlank { null } ?: "Scene $n"
}

// ── Play: what changes most, live ──────────────────────────────────────

@Composable
private fun PlayPage(c: RemoteController, wide: Boolean) {
    if (wide) {
        Row(Modifier.height(IntrinsicSize.Max), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            VolumeModule(c, Modifier.weight(1f))
            EffectsModule(c, Modifier.weight(1.5f))
        }
    } else {
        VolumeModule(c)
        EffectsModule(c)
    }
}

@Composable
private fun VolumeModule(c: RemoteController, modifier: Modifier = Modifier) {
    Module("Volume", modifier) {
        Knob(
            sceneTitle(c),
            c.sceneLevel,
            -20f..20f,
            c::changeSceneLevel,
            Modifier.align(Alignment.CenterHorizontally),
            diameter = 150.dp,
            default = 0f,
            step = 0.5f,
            format = { formatSigned(it, "dB") },
            warmth = 0.35f,
        )
        Hint("Louder or softer for this scene only, like a lead boost. Double-click for 0 dB.")
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun EffectsModule(c: RemoteController, modifier: Modifier = Modifier) {
    Module("Effects", modifier) {
        FlowRow(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(18.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            for (b in c.blocks) {
                val on = c.bypassed[b.id] == false
                Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Rocker(b.label, on, { c.setBypassed(b, !it) }, marked = false, width = 30.dp, height = 54.dp)
                    Printed(b.label, color = if (on) Palette.text else Palette.textDim)
                }
            }
        }
        Spacer(Modifier.weight(1f))
        Hint("On or off in ${sceneTitle(c)}. Other scenes keep their own.")
    }
}

// ── Tone: the sound of the channels this scene uses ────────────────────

@Composable
private fun TonePage(c: RemoteController, wide: Boolean) {
    val frames = CONTROLS.filter { (block, _) -> c.blocks.any { it.id == block } }
    if (frames.isEmpty()) {
        Hint("This preset has no amp, delay or reverb block.")
        return
    }
    Hint("These knobs change the channel ${sceneTitle(c)} uses. Scenes on the same channel change too.")
    val first = frames.first()
    val rest = frames.drop(1)
    ToneFrame(c, first.first, first.second)
    if (wide) {
        rest.chunked(2).forEach { pair ->
            Row(Modifier.height(IntrinsicSize.Max), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                pair.forEach { (block, controls) -> ToneFrame(c, block, controls, Modifier.weight(1f)) }
                if (pair.size == 1) Spacer(Modifier.weight(1f))
            }
        }
    } else {
        rest.forEach { (block, controls) -> ToneFrame(c, block, controls) }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ToneFrame(c: RemoteController, block: String, controls: List<Control>, modifier: Modifier = Modifier) {
    Module(block, modifier) {
        if (block in TYPED_BLOCKS) c.types[block]?.let { TypeField(c, block, it) }
        FlowRow(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceEvenly,
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            for (k in controls) {
                val v = c.values[k.key] ?: continue
                Knob(k.label, v.coerceIn(k.range), k.range, { c.setValue(k, it) }, diameter = 84.dp, default = k.default, step = k.step, format = k.format)
            }
        }
        Spacer(Modifier.weight(1f))
        HINTS[block]?.let { Hint(it) }
    }
}

private val HINTS = mapOf(
    "Delay" to "Mix: how loud the echoes are. Time: the gap between them.",
    "Reverb" to "Mix: how much room you hear. Time: how long it rings.",
)

/** A type picker that reads as a field: the choice is the point. */
@Composable
private fun TypeField(c: RemoteController, block: String, selected: String) {
    var open by remember { mutableStateOf(false) }
    Box {
        Row(
            Modifier.fillMaxWidth().well().clickable(role = Role.DropdownList) { open = true }.padding(horizontal = 12.dp, vertical = 11.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Printed("Type", Modifier.width(48.dp))
            Text(selected, style = MaterialTheme.typography.bodyMedium, color = Palette.text, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
            Text("▾", color = Palette.textDim)
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            c.typeNames(block).forEach { name ->
                DropdownMenuItem(
                    text = { Text(name, style = MaterialTheme.typography.bodyMedium, color = if (name == selected) Palette.lamp else Palette.text) },
                    onClick = { open = false; c.setType(block, name) },
                )
            }
        }
    }
}

// ── Scenes: the order and names, which need everything else saved ──────

@Composable
private fun ScenesPage(c: RemoteController, onRename: (Int) -> Unit, onDiscard: () -> Unit) {
    Module("Order and names") {
        if (c.liveEdits) {
            // The one thing in the way, with the way out next to it.
            Column(Modifier.fillMaxWidth().well(8.dp).padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Lamp(Palette.warn)
                    Text(
                        "Save or discard your changes first. Moving scenes reloads the preset.",
                        style = MaterialTheme.typography.bodyMedium,
                        modifier = Modifier.weight(1f),
                    )
                }
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End), verticalAlignment = Alignment.CenterVertically) {
                    PrintedButton("Discard", Palette.textDim, onDiscard, enabled = !c.busy)
                    KeyButton("Save", c::save, enabled = !c.busy)
                }
            }
        } else {
            Hint("A scene takes everything in it along when it moves: effects, channels, volume.")
        }
        val enabled = !c.liveEdits && !c.busy
        val current = c.current?.scene?.toInt()
        Column(Modifier.fillMaxWidth().well(8.dp).padding(vertical = 4.dp)) {
            for (n in 1..SCENES) {
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Lamp(Palette.lamp, lit = n == current, diameter = 7.dp)
                    Printed("$n", Modifier.width(20.dp), size = 16.sp, color = if (n == current) Palette.lamp else Palette.textDim)
                    Text(
                        c.sceneNames.getOrNull(n - 1)?.ifBlank { null } ?: "Scene $n",
                        style = MaterialTheme.typography.bodyMedium,
                        color = if (enabled) Palette.text else Palette.textDim,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    PrintedButton("Rename", Palette.textDim, { onRename(n) }, enabled = enabled)
                    PrintedButton("Up", Palette.text, { c.moveScene(n, n - 1) }, enabled = enabled && n > 1)
                    PrintedButton("Down", Palette.text, { c.moveScene(n, n + 1) }, enabled = enabled && n < SCENES)
                }
            }
        }
        if (c.unsaved && !c.liveEdits) Hint("The new order plays now. Save keeps it.", color = Palette.lamp)
    }
}

// ── occasional jobs ────────────────────────────────────────────────────

@Composable
private fun PresetsDialog(c: RemoteController, close: () -> Unit) {
    PanelDialog("Presets", close, actions = {
        PrintedButton("Write a file…", Palette.textDim, { close(); c.pickForWrite() }, enabled = !c.busy)
        Spacer(Modifier.weight(1f))
        PrintedButton("Close", Palette.text, close)
    }) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            PrintedButton("Prev", Palette.text, { c.showBank(c.bankStart - BANK_SIZE) }, enabled = !c.busy)
            Printed(
                "Slots ${c.bankStart}–${c.bankStart + BANK_SIZE - 1}",
                Modifier.weight(1f),
                size = 17.sp,
                color = Palette.text,
                align = TextAlign.Center,
            )
            PrintedButton("Next", Palette.text, { c.showBank(c.bankStart + BANK_SIZE) }, enabled = !c.busy)
        }
        Column(Modifier.fillMaxWidth().heightIn(max = 440.dp).well(8.dp).verticalScroll(rememberScrollState()).padding(vertical = 4.dp)) {
            for ((slot, name) in c.bank) {
                val here = slot == c.current?.slot?.toInt()
                val empty = name == "<EMPTY>"
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clickable(enabled = !c.busy && !here, role = Role.Button) { close(); c.load(slot) }
                        .padding(horizontal = 12.dp, vertical = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Lamp(Palette.lamp, lit = here, diameter = 7.dp)
                    Printed("$slot", Modifier.width(34.dp), color = if (here) Palette.lamp else Palette.textDim)
                    Text(
                        if (empty) "Empty" else name,
                        style = MaterialTheme.typography.bodyMedium,
                        color = if (here) Palette.text else if (empty) Palette.unlit else Palette.textDim,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    if (!empty) PrintedButton("Export", Palette.textDim, { c.export(slot) }, enabled = !c.busy)
                }
            }
        }
        Hint("Pick a preset to play it. Export saves a copy as a file.")
    }
}

@Composable
private fun RenameDialog(c: RemoteController, scene: Int, close: () -> Unit) {
    val old = c.sceneNames.getOrNull(scene - 1).orEmpty()
    var text by remember { mutableStateOf(old) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    val ready = text.isNotBlank() && text != old
    fun done() {
        close()
        c.renameScene(scene, text)
    }
    PanelDialog("Scene $scene name", close, actions = {
        PrintedButton("Cancel", Palette.textDim, close)
        KeyButton("Rename", ::done, enabled = ready)
    }) {
        BasicTextField(
            value = text,
            onValueChange = { text = it.filter { ch -> ch.code in 32..126 }.take(31) },
            singleLine = true,
            textStyle = MaterialTheme.typography.bodyMedium.copy(color = Palette.text, fontSize = 16.sp),
            cursorBrush = SolidColor(Palette.lamp),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { if (ready) done() }),
            modifier = Modifier.fillMaxWidth().focusRequester(focus).well().padding(horizontal = 12.dp, vertical = 11.dp),
        )
        Hint("Up to 31 letters, as the FM3 screen shows them. Save keeps the new name.")
    }
}

@Composable
private fun DiscardDialog(c: RemoteController, close: () -> Unit) {
    PanelDialog("Discard changes?", close, actions = {
        PrintedButton("Keep", Palette.text, close)
        KeyButton("Discard", { close(); c.discard() }, color = Palette.warn)
    }) {
        Text("The preset goes back to how it is stored in slot ${c.slot}.", style = MaterialTheme.typography.bodyMedium)
    }
}

@Composable
private fun ConfirmDialogs(c: RemoteController) {
    c.pendingLoad?.let { slot ->
        PanelDialog("Leave without saving?", c::cancelLoad, actions = {
            PrintedButton("Stay", Palette.text, c::cancelLoad)
            KeyButton("Load $slot", c::confirmLoad, color = Palette.warn)
        }) {
            Text("Your changes to \"${c.current?.name}\" are not saved. Loading slot $slot drops them.", style = MaterialTheme.typography.bodyMedium)
        }
    }
    c.pendingWrite?.let { w ->
        val where = w.summary.targetSlot?.let { "slot $it" } ?: "the edit buffer (nothing is stored)"
        PanelDialog("Write \"${w.summary.name}\"?", c::cancelWrite, actions = {
            PrintedButton("Cancel", Palette.text, c::cancelWrite)
            KeyButton("Write", c::confirmWrite, color = Palette.warn)
        }) {
            Text("Destination: $where", style = MaterialTheme.typography.bodyMedium)
            w.slotHolds?.let { Text("That slot now holds: $it. It will be replaced.", style = MaterialTheme.typography.bodyMedium) }
            Hint("Blocks: ${w.summary.blocks.joinToString(", ")}")
            if (!w.summary.crcValid) Text("Warning: the file's checksum is invalid.", color = Palette.bad)
        }
    }
}
