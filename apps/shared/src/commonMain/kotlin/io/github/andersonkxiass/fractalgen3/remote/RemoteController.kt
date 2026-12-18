package io.github.andersonkxiass.fractalgen3.remote

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import io.github.andersonkxiass.fractalgen3.CurrentPreset
import io.github.andersonkxiass.fractalgen3.Fm3
import io.github.andersonkxiass.fractalgen3.PresetSummary
import io.github.andersonkxiass.fractalgen3.summarizePreset
import java.util.concurrent.Executors
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

const val BANK_SIZE = 16
const val LAST_SLOT = 511

/** A file the user picked, waiting for confirmation before it is written. */
class PendingWrite(val bytes: ByteArray, val summary: PresetSummary, val slotHolds: String?)

/**
 * Screen state and the actions on a unit. Device calls block until the unit
 * confirms, so they run one at a time on their own thread; state changes happen
 * on [scope]'s (main) thread.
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

    private val fm3: Fm3 get() = link?.fm3 ?: error("not connected")

    /** Runs [block] and reports its outcome in [status]. Device calls inside go through [io]. */
    private fun run(label: String, block: suspend () -> String) {
        if (busy) return
        busy = true
        status = "$label…"
        scope.launch {
            status = try {
                block()
            } catch (e: Exception) {
                "$label failed: ${e.message}"
            }
            busy = false
        }
    }

    private suspend fun <T> io(call: Fm3.() -> T): T = withContext(deviceThread) { fm3.call() }

    fun connect() = run("Connecting") {
        link?.close()
        link = access.open()
        connected = true
        refreshNow()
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
        status = reason
    }

    private suspend fun refreshNow() {
        current = io { current() }
    }

    private suspend fun loadBankNow() {
        bank.clear()
        for (slot in bankStart until minOf(bankStart + BANK_SIZE, LAST_SLOT + 1)) {
            bank.add(slot to io { presetName(slot.toUShort()) })
        }
    }

    fun refresh() = run("Reading") { refreshNow(); "Up to date" }

    fun setScene(scene: Int) = run("Scene $scene") {
        val got = io { setScene(scene.toUByte()) }
        refreshNow()
        "Scene $got"
    }

    fun showBank(start: Int) {
        if (busy) return
        bankStart = start.coerceIn(0, LAST_SLOT - BANK_SIZE + 1)
        run("Reading names") { loadBankNow(); "Slots $bankStart to ${bankStart + BANK_SIZE - 1}" }
    }

    fun load(slot: Int) = run("Loading $slot") {
        io { switchPreset(slot.toUShort()) }
        refreshNow()
        "Loaded $slot"
    }

    fun export(slot: Int) = run("Exporting $slot") {
        val bytes = io { exportPreset(slot.toUShort()) }
        val name = summarizePreset(bytes).name.replace(Regex("[^A-Za-z0-9 _-]"), "").trim()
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
        status = "Write cancelled"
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
