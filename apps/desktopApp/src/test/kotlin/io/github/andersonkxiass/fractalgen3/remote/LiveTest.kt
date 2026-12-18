package io.github.andersonkxiass.fractalgen3.remote

import io.github.andersonkxiass.fractalgen3.PresetFile
import java.io.File
import kotlin.io.path.createTempDirectory
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob

/**
 * The screen's actions against a real unit, run only with FM3_LIVE=1. It works on a
 * scratch slot (FM3_LIVE_SLOT, 491..493, default 492): edits, saves, moves a scene,
 * then writes the slot's original bytes back and checks they are stored unchanged.
 * Close every other editor first: the serial port is exclusive.
 */
class LiveTest {

    /** Keeps backups in a temporary folder, and plays back a file "picked" by the test. */
    private class TestFiles : FileAccess {
        val dir: File = createTempDirectory("fm3-remote-live").toFile()
        val backups = mutableListOf<File>()
        var toOpen: ByteArray? = null
        var saved: ByteArray? = null
        override suspend fun openSyx() = toOpen
        override suspend fun save(suggestedName: String, bytes: ByteArray): Boolean {
            saved = bytes
            return true
        }
        override suspend fun keepBackup(fileName: String, bytes: ByteArray): String {
            val f = File(dir, fileName).apply { writeBytes(bytes) }
            backups += f
            return f.path
        }
    }

    @Test
    fun editsSavesAndMovesScenesOnAScratchSlot() {
        if (System.getenv("FM3_LIVE") != "1") return
        val slot = System.getenv("FM3_LIVE_SLOT")?.toInt() ?: 492
        require(slot in 491..493) { "use a scratch slot, 491..493" }

        val files = TestFiles()
        val c = RemoteController(CoroutineScope(SupervisorJob() + Dispatchers.Default), DesktopUnitAccess(), files)
        fun step(what: String, action: () -> Unit) {
            action()
            c.waitIdle()
            println("$what -> ${c.status}")
            check(c.statusKind != StatusKind.PROBLEM) { "$what: ${c.status}" }
        }

        step("connect") { c.connect() }
        val start = c.current!!
        step("export the original") { c.export(slot) }
        val original = files.saved!!
        try {
            step("load $slot") { c.load(slot) }
            assertEquals(slot, c.current!!.slot.toInt())
            val names = c.sceneNames.toList()
            val scene = c.current!!.scene.toInt()
            val gain = CONTROLS.first { it.first == "Amp" }.second.first()

            // Live edits: heard at once, not stored.
            step("gain 6.5") { c.setValue(gain, 6.5f) }
            step("scene level +2") { c.changeSceneLevel(2f) }
            val drive = c.blocks.firstOrNull { it.id == "Drive" }
            val driveWasOff = drive?.let { c.bypassed[it.id] }
            if (drive != null) step("drive toggled") { c.setBypassed(drive, driveWasOff != true) }
            step("read back") { c.refresh() }
            assertNear(6.5f, c.values[gain.key], 0.05f, "gain on the unit")
            assertNear(2f, c.sceneLevel, 0.05f, "scene level on the unit")
            if (drive != null) assertEquals(driveWasOff != true, c.bypassed[drive.id], "drive switch on the unit")
            assertTrue(c.unsaved && c.liveEdits)
            assertNotNull(c.arrangeBlocked, "moving scenes must wait for a save")

            // Save: backs up the slot first, then stores; the stored copy now has the edits.
            step("save") { c.save() }
            assertEquals(1, files.backups.size)
            assertSame(original, files.backups[0].readBytes(), "backup holds the slot as it was")
            assertTrue(!c.unsaved)
            assertNear(6.5f, c.values[gain.key], 0.05f, "gain after save")
            assertNear(2f, c.sceneLevel, 0.05f, "scene level after save")

            // Rename, then discard: the stored name stays.
            step("rename scene 8") { c.renameScene(8, "TEST NAME") }
            assertEquals("TEST NAME", c.sceneNames[7])
            step("discard") { c.discard() }
            assertEquals(names[7], c.sceneNames[7], "discard restores the stored name")

            // Move scene 3 to the top and save: names and settings travel with it.
            step("move scene 3 to 1") { c.moveScene(3, 1) }
            assertEquals(listOf(names[2], names[0], names[1]) + names.drop(3), c.sceneNames.toList())
            step("save the order") { c.save() }
            step("scene 1") { c.setScene(1) }
            assertEquals(names[2], c.sceneNames[0])
            step("export the result") { c.export(slot) }
            val stored = PresetFile(files.saved!!).use { it.sceneNames() }
            assertEquals(c.sceneNames.toList(), stored, "stored names follow the move")
            assertNull(c.arrangeBlocked)
            println("scene $scene of the original was edited; the order is now $stored")
        } finally {
            // Put the slot back exactly as it was, and the unit where it was.
            files.toOpen = original
            step("pick the original") { c.pickForWrite() }
            step("write it back") { c.confirmWrite() }
            step("export again") { c.export(slot) }
            assertSame(original, files.saved!!, "slot $slot restored byte for byte")
            step("back to ${start.slot}") {
                c.load(start.slot.toInt())
                if (c.pendingLoad != null) c.confirmLoad()
            }
            step("scene ${start.scene}") { c.setScene(start.scene.toInt()) }
            c.disconnected("done")
        }
    }
}
