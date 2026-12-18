package io.github.andersonkxiass.fractalgen3.remote

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import io.github.andersonkxiass.fractalgen3.CurrentPreset
import io.github.andersonkxiass.fractalgen3.Fm3
import io.github.andersonkxiass.fractalgen3.PlacedBlock
import io.github.andersonkxiass.fractalgen3.PresetFile
import io.github.andersonkxiass.fractalgen3.PresetSummary
import io.github.andersonkxiass.fractalgen3.blockTypes
import io.github.andersonkxiass.fractalgen3.summarizePreset
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter
import java.util.concurrent.Executors
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

const val BANK_SIZE = 16
const val LAST_SLOT = 511
const val SCENES = 8

/** A file the user picked, waiting for confirmation before it is written. */
class PendingWrite(val bytes: ByteArray, val summary: PresetSummary, val slotHolds: String?)

/** How a status line reads: a plain note, or something that went wrong. */
enum class StatusKind { NOTE, WORKING, DONE, PROBLEM }

/**
 * Screen state and the actions on a unit. Device calls block until the unit
 * confirms, so they run one at a time on their own thread; state changes happen
 * on [scope]'s (main) thread.
 *
 * Knob, switch and level changes go to the unit at once but are not stored until
 * [save]. Scene moves and renames are made on a copy of the stored preset and sent
 * whole, so they need the knob changes saved or discarded first.
 */
class RemoteController(
    private val scope: CoroutineScope,
    private val access: UnitAccess,
    private val files: FileAccess,
) {
    private val deviceThread = Executors.newSingleThreadExecutor { Thread(it, "unit-io").apply { isDaemon = true } }
        .asCoroutineDispatcher()
    private var link: UnitLink? = null

    var status by mutableStateOf("Not connected")
        private set
    var statusKind by mutableStateOf(StatusKind.NOTE)
        private set
    var busy by mutableStateOf(false)
        private set
    var connected by mutableStateOf(false)
        private set
    var current by mutableStateOf<CurrentPreset?>(null)
        private set
    var bankStart by mutableStateOf(480)
        private set
    val bank = mutableStateListOf<Pair<Int, String>>()
    var pendingWrite by mutableStateOf<PendingWrite?>(null)
        private set

    // ── the preset being played ────────────────────────────────────────

    /** Effect blocks on the grid, in signal order. */
    val blocks = mutableStateListOf<PlacedBlock>()
    val sceneNames = mutableStateListOf<String>()
    /** Block id to "switched off in this scene". */
    val bypassed = mutableStateMapOf<String, Boolean>()
    /** Control key ([Control.key]) to its value in display units. */
    val values = mutableStateMapOf<String, Float>()
    /** Block id to its type name, for blocks with a type list. */
    val types = mutableStateMapOf<String, String>()
    var sceneLevel by mutableStateOf(0f)
        private set
    /** Changes sent to the unit and not stored yet. */
    var unsaved by mutableStateOf(false)
        private set
    /** Some of [unsaved] are knob, switch or level changes, which a scene move would drop. */
    var liveEdits by mutableStateOf(false)
        private set
    /** The slot the open preset is stored in. */
    var slot by mutableStateOf<Int?>(null)
        private set
    /** The stored preset with any scene moves and renames applied. */
    private var working: PresetFile? = null
    /** A slot the user asked to load while changes were unsaved. */
    var pendingLoad by mutableStateOf<Int?>(null)
        private set

    private val fm3: Fm3 get() = link?.fm3 ?: error("not connected")

    private fun note(text: String, kind: StatusKind) {
        status = text
        statusKind = kind
    }

    /** Runs [block] and reports its outcome in [status]. Device calls inside go through [io]. */
    private fun run(label: String, block: suspend () -> String) {
        if (busy) return
        busy = true
        note("$label…", StatusKind.WORKING)
        scope.launch {
            try {
                note(block(), StatusKind.DONE)
            } catch (e: Exception) {
                note("$label failed: ${e.message}", StatusKind.PROBLEM)
            }
            busy = false
        }
    }

    private suspend fun <T> io(call: Fm3.() -> T): T = withContext(deviceThread) { fm3.call() }

    // Live changes: the newest value per key wins, so a fast knob drag sends what it
    // ends on rather than every step on the way.
    private val queue = LinkedHashMap<String, suspend () -> Unit>()
    private var sending = false

    private fun send(key: String, call: suspend () -> Unit) {
        queue.remove(key)
        queue[key] = call
        if (sending) return
        sending = true
        scope.launch {
            while (queue.isNotEmpty()) {
                val k = queue.keys.first()
                val next = queue.remove(k)!!
                try {
                    next()
                } catch (e: Exception) {
                    note("The unit did not take that: ${e.message}", StatusKind.PROBLEM)
                }
            }
            sending = false
        }
    }

    /** Clears a problem the user has read. */
    fun dismissStatus() = note("", StatusKind.NOTE)

    /** Nothing running and nothing waiting to be sent. */
    val idle: Boolean get() = !busy && !sending && queue.isEmpty()

    private fun edited() {
        unsaved = true
        liveEdits = true
    }

    fun connect() = run("Connecting") {
        link?.close()
        link = access.open()
        connected = true
        openPreset()
        loadBankNow()
        "Connected"
    }

    /** The unit went away (unplugged) or the app is closing. */
    fun disconnected(reason: String = "Unit unplugged") {
        link?.close()
        link = null
        connected = false
        current = null
        bank.clear()
        pendingWrite = null
        blocks.clear()
        sceneNames.clear()
        unsaved = false
        liveEdits = false
        working = null
        slot = null
        queue.clear()
        note(reason, StatusKind.PROBLEM)
    }

    private suspend fun refreshNow() {
        current = io { current() }
    }

    /** Reads the preset the unit is on: its stored layout, then the current scene. */
    private suspend fun openPreset() {
        refreshNow()
        val s = current!!.slot.toInt()
        val file = PresetFile(io { exportPreset(s.toUShort()) })
        working?.close()
        working = file
        slot = s
        blocks.clear()
        blocks.addAll(file.placedBlocks())
        sceneNames.clear()
        sceneNames.addAll(file.sceneNames())
        unsaved = false
        liveEdits = false
        readScene()
    }

    /** What depends on the scene: switches, the channels' knob values, the scene level. */
    private suspend fun readScene() {
        val scene = current?.scene ?: return
        for (b in blocks) bypassed[b.id] = io { bypassed(b.id) }
        sceneLevel = io { sceneLevel(scene) }.toFloat()
        values.clear()
        types.clear()
        for ((block, controls) in CONTROLS) {
            if (blocks.none { it.id == block }) continue
            val read = io { values(block, controls.map { it.param }) }
            controls.zip(read).forEach { (c, r) -> r.value?.let { values[c.key] = it.toFloat() } }
        }
        for (block in TYPED_BLOCKS) {
            if (blocks.none { it.id == block }) continue
            io { values(block, listOf("type")) }.first().option?.let { types[block] = it }
        }
    }

    private suspend fun loadBankNow() {
        bank.clear()
        for (s in bankStart until minOf(bankStart + BANK_SIZE, LAST_SLOT + 1)) {
            bank.add(s to io { presetName(s.toUShort()) })
        }
    }

    fun refresh() = run("Reading") {
        if (unsaved) {
            refreshNow()
            readScene()
        } else {
            openPreset()
        }
        "Up to date"
    }

    fun setScene(scene: Int) = run("Scene $scene") {
        val got = io { setScene(scene.toUByte()) }
        refreshNow()
        readScene()
        "Scene $got${sceneNames.getOrNull(got.toInt() - 1)?.let { " · $it" } ?: ""}"
    }

    // ── live controls ──────────────────────────────────────────────────

    fun setValue(c: Control, value: Float) {
        values[c.key] = value
        edited()
        send(c.key) {
            val r = io { setValue(c.block, c.param, value.toDouble()) }
            note("${c.blockLabel} ${c.label}: ${r.shown ?: c.format(value)}", StatusKind.NOTE)
        }
    }

    fun setBypassed(block: PlacedBlock, off: Boolean) {
        bypassed[block.id] = off
        edited()
        send("bypass/${block.id}") {
            io { setBypass(block.id, off) }
            note("${block.label} ${if (off) "off" else "on"} in scene ${current?.scene}", StatusKind.NOTE)
        }
    }

    fun changeSceneLevel(db: Float) {
        val scene = current?.scene ?: return
        sceneLevel = db
        edited()
        send("level/$scene") {
            val r = io { setSceneLevel(scene, db.toDouble()) }
            note("Scene $scene level ${r.shown ?: formatSigned(db, "dB")}", StatusKind.NOTE)
        }
    }

    fun typeNames(block: String): List<String> = typeCache.getOrPut(block) {
        blockTypes(block).map { it.name }.filter { it.isNotBlank() }
    }

    private val typeCache = HashMap<String, List<String>>()

    fun setType(block: String, name: String) {
        types[block] = name
        edited()
        send("type/$block") {
            val r = io { setOption(block, "type", name) }
            note("$block type: ${r.shown ?: name}", StatusKind.NOTE)
        }
    }

    // ── arranging scenes ───────────────────────────────────────────────

    /** Why scenes cannot be moved or renamed right now, or null if they can. */
    val arrangeBlocked: String?
        get() = when {
            !connected || working == null -> "Connect to a unit first."
            liveEdits -> "Save or discard the changes you made first: arranging reloads the preset."
            else -> null
        }

    fun moveScene(from: Int, to: Int) {
        if (to !in 1..SCENES || from == to) return
        arrange("Moving scene $from") {
            it.moveScene(from.toUByte(), to.toUByte())
            "Scene $from is now scene $to. Save to keep it."
        }
    }

    fun renameScene(scene: Int, name: String) {
        val clean = name.filter { it.code in 32..126 }.trim().take(31)
        if (clean == sceneNames.getOrNull(scene - 1)) return
        arrange("Renaming scene $scene") {
            it.setSceneName(scene.toUByte(), clean)
            "Scene $scene is now \"$clean\". Save to keep it."
        }
    }

    /** Applies [change] to the working copy and plays it from the edit buffer. */
    private fun arrange(label: String, change: (PresetFile) -> String) {
        arrangeBlocked?.let { note(it, StatusKind.PROBLEM); return }
        val file = working ?: return
        run(label) {
            val done = change(file)
            file.setTargetSlot(null)
            val bytes = file.toSyx()
            io { sendPreset(bytes) }
            sceneNames.clear()
            sceneNames.addAll(file.sceneNames())
            unsaved = true
            refreshNow()
            readScene()
            done
        }
    }

    // ── saving ─────────────────────────────────────────────────────────

    /** Backs up what the slot holds now, then stores the unit's current sound in it. */
    fun save() {
        val s = slot ?: return
        run("Saving to $s") {
            val before = io { exportPreset(s.toUShort()) }
            val name = safeName(summarizePreset(before).name)
            val stamp = LocalDateTime.now().format(DateTimeFormatter.ofPattern("yyyy-MM-dd HHmmss"))
            val where = files.keepBackup("$s $name $stamp.syx", before)
            io { storePreset(s.toUShort()) }
            openPreset()
            loadBankNow()
            "Saved to slot $s. The previous version is backed up in $where"
        }
    }

    /** Drops the unsaved changes by loading the stored preset again. */
    fun discard() {
        val s = slot ?: return
        run("Discarding") {
            io { switchPreset(s.toUShort()) }
            openPreset()
            "Changes discarded"
        }
    }

    // ── the library ────────────────────────────────────────────────────

    fun showBank(start: Int) {
        if (busy) return
        bankStart = start.coerceIn(0, LAST_SLOT - BANK_SIZE + 1)
        run("Reading names") { loadBankNow(); "Slots $bankStart to ${bankStart + BANK_SIZE - 1}" }
    }

    fun load(slot: Int) {
        if (unsaved) {
            pendingLoad = slot
            return
        }
        loadNow(slot)
    }

    fun confirmLoad() {
        val s = pendingLoad ?: return
        pendingLoad = null
        loadNow(s)
    }

    fun cancelLoad() {
        pendingLoad = null
    }

    private fun loadNow(slot: Int) = run("Loading $slot") {
        io { switchPreset(slot.toUShort()) }
        openPreset()
        "Loaded $slot"
    }

    fun export(slot: Int) = run("Exporting $slot") {
        val bytes = io { exportPreset(slot.toUShort()) }
        val name = safeName(summarizePreset(bytes).name)
        if (files.save("$slot $name.syx", bytes)) "Exported $slot (${bytes.size} bytes)" else "Export cancelled"
    }

    /** Reads a picked file and asks for confirmation, showing what its target slot holds now. */
    fun pickForWrite() = run("Checking the file") {
        val bytes = files.openSyx() ?: return@run "Cancelled"
        val summary = summarizePreset(bytes)
        val holds = summary.targetSlot?.let { io { presetName(it) } }
        pendingWrite = PendingWrite(bytes, summary, holds)
        "Confirm the write"
    }

    fun cancelWrite() {
        pendingWrite = null
        note("Write cancelled", StatusKind.NOTE)
    }

    fun confirmWrite() {
        val w = pendingWrite ?: return
        pendingWrite = null
        run("Writing") {
            io { sendPreset(w.bytes) }
            loadBankNow()
            val where = w.summary.targetSlot?.let { "slot $it" } ?: "the edit buffer"
            "Written to $where, confirmed by the unit"
        }
    }
}

private fun safeName(name: String) = name.replace(Regex("[^A-Za-z0-9 _-]"), "").trim()

/** A knob on the screen and the parameter it turns. */
class Control(
    val block: String,
    val blockLabel: String,
    val param: String,
    val label: String,
    val range: ClosedFloatingPointRange<Float>,
    val default: Float,
    val step: Float,
    val format: (Float) -> String,
) {
    val key get() = "$block/$param"
}

private fun knob10(block: String, label: String, param: String, title: String) =
    Control(block, label, param, title, 0f..10f, 5f, 0.1f) { formatFixed(it, 1) }

private fun percent(block: String, label: String, param: String, title: String, default: Float) =
    Control(block, label, param, title, 0f..100f, default, 1f) { "${formatFixed(it, 0)} %" }

/** The knobs the screen shows, by block. Ranges are narrowed to what is useful by hand. */
val CONTROLS: List<Pair<String, List<Control>>> = listOf(
    "Amp" to listOf(
        knob10("Amp", "Amp", "DISTORT_DRIVE", "Gain"),
        knob10("Amp", "Amp", "DISTORT_BASS", "Bass"),
        knob10("Amp", "Amp", "DISTORT_MID", "Mid"),
        knob10("Amp", "Amp", "DISTORT_TREBLE", "Treble"),
        knob10("Amp", "Amp", "DISTORT_MASTER", "Master"),
    ),
    "Delay" to listOf(
        percent("Delay", "Delay", "DELAY_MIX", "Mix", 25f),
        Control("Delay", "Delay", "DELAY_TIME", "Time", 1f..2000f, 375f, 5f) { "${formatFixed(it, 0)} ms" },
        Control("Delay", "Delay", "DELAY_FEED", "Feedback", 0f..100f, 30f, 1f) { "${formatFixed(it, 0)} %" },
    ),
    "Reverb" to listOf(
        percent("Reverb", "Reverb", "REVERB_MIX", "Mix", 25f),
        Control("Reverb", "Reverb", "REVERB_TIME", "Time", 0.1f..20f, 2f, 0.1f) { "${formatFixed(it, 1)} s" },
    ),
)

/** Blocks whose type the screen lets the user pick. */
val TYPED_BLOCKS = listOf("Delay", "Reverb")

/** [value] with [decimals] places, without platform formatting. */
fun formatFixed(value: Float, decimals: Int): String {
    var scale = 1
    repeat(decimals) { scale *= 10 }
    val n = kotlin.math.round(value * scale).toLong()
    val sign = if (n < 0) "-" else ""
    val a = kotlin.math.abs(n)
    return if (decimals == 0) "$sign$a" else "$sign${a / scale}.${(a % scale).toString().padStart(decimals, '0')}"
}

fun formatSigned(value: Float, unit: String): String {
    val text = formatFixed(value, 1)
    return "${if (value > 0.04f) "+" else ""}$text $unit"
}
