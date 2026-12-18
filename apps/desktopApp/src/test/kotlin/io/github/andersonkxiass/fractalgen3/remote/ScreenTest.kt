package io.github.andersonkxiass.fractalgen3.remote

import androidx.compose.ui.ImageComposeScene
import androidx.compose.ui.unit.Density
import io.github.andersonkxiass.fractalgen3.CurrentPreset
import io.github.andersonkxiass.fractalgen3.Fm3
import io.github.andersonkxiass.fractalgen3.NoHandle
import io.github.andersonkxiass.fractalgen3.ParamReading
import io.github.andersonkxiass.fractalgen3.PresetFile
import io.github.andersonkxiass.fractalgen3.SetResult
import io.github.andersonkxiass.fractalgen3.paramInfo
import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import org.jetbrains.skia.EncodedImageFormat

/**
 * Renders the screen off-screen, wide and narrow, into build/screenshots/: a look at
 * the UI without a window or a unit. A unit is played by [FakeUnit], which serves a
 * preset file named by FM3_SAMPLE_SYX (kept out of the repository). Without it, only
 * the not-connected screen is drawn.
 */
class ScreenTest {

    /** Answers like a unit on slot 492, scene 2, from a stored preset file. */
    private class FakeUnit(private val syx: ByteArray) : Fm3(NoHandle) {
        private var scene: UByte = 2u
        override fun current() = CurrentPreset(492u, PresetFile(syx).use { it.name() }, scene)
        override fun exportPreset(slot: UShort) = syx
        override fun presetName(slot: UShort) = if (slot.toInt() == 492) PresetFile(syx).use { it.name() } else "<EMPTY>"
        override fun setScene(scene: UByte): UByte { this.scene = scene; return scene }
        override fun bypassed(block: String) = block in setOf("Drive", "Plex Delay", "Chorus")
        override fun sceneLevel(scene: UByte) = 1.5
        override fun values(block: String, params: List<String>) = params.map { p ->
            val info = paramInfo(block, p)
            val sample = mapOf(
                "DISTORT_DRIVE" to 4.2, "DISTORT_BASS" to 6.0, "DISTORT_MID" to 5.3, "DISTORT_TREBLE" to 6.8,
                "DISTORT_MASTER" to 7.5, "DELAY_MIX" to 22.0, "DELAY_TIME" to 375.0, "DELAY_FEED" to 35.0,
                "REVERB_MIX" to 28.0, "REVERB_TIME" to 3.2,
            )
            ParamReading(info, 0u, sample[info.symbol], if (info.discrete) info.options.firstOrNull { it.isNotBlank() } else null)
        }
        override fun setValue(block: String, param: String, value: Double) = SetResult(0u, null)
        override fun close() = Unit
    }

    private class NoFiles : FileAccess {
        override suspend fun openSyx(): ByteArray? = null
        override suspend fun save(suggestedName: String, bytes: ByteArray) = false
        override suspend fun keepBackup(fileName: String, bytes: ByteArray) = "nowhere"
    }

    private fun controller(unit: Fm3?): RemoteController {
        val access = object : UnitAccess {
            override suspend fun open() = UnitLink(unit ?: error("No unit found. Connect it over USB."))
        }
        return RemoteController(CoroutineScope(SupervisorJob() + Dispatchers.Default), access, NoFiles())
    }

    private fun render(c: RemoteController, name: String, width: Int, height: Int, page: Page = Page.PLAY) {
        val scene = ImageComposeScene(width, height, Density(1f)) { RemoteApp(c, labelFont, page) }
        scene.render(0)
        val image = scene.render(1_000_000_000)
        scene.close()
        val out = File("build/screenshots/$name.png").apply { parentFile.mkdirs() }
        out.writeBytes(image.encodeToData(EncodedImageFormat.PNG)!!.bytes)
        println("screenshot: ${out.absolutePath}")
    }

    @Test
    fun rendersTheScreen() {
        val sample = System.getenv("FM3_SAMPLE_SYX")?.let(::File)?.takeIf { it.exists() }
        val c = controller(sample?.let { FakeUnit(it.readBytes()) })
        c.connect()
        c.waitIdle()
        if (sample == null) {
            render(c, "not-connected", 1120, 700)
            return
        }
        assertTrue(c.connected, c.status)
        for (page in Page.entries) {
            render(c, "wide-${page.name.lowercase()}", 1120, 1000, page)
            render(c, "narrow-${page.name.lowercase()}", 430, 1500, page)
        }
        // A knob turned: the save area lights and the scene list asks to save first.
        c.setValue(CONTROLS.first().second.first(), 6.5f)
        c.waitIdle()
        render(c, "wide-scenes-unsaved", 1120, 1000, Page.SCENES)
    }
}

/** Waits until the controller has nothing running or queued. */
fun RemoteController.waitIdle(timeoutMs: Long = 60_000) {
    val end = System.currentTimeMillis() + timeoutMs
    Thread.sleep(50)
    while (!idle) {
        check(System.currentTimeMillis() < end) { "still busy: $status" }
        Thread.sleep(50)
    }
}

internal fun assertNear(expected: Float, actual: Float?, tolerance: Float, what: String) {
    assertTrue(actual != null && kotlin.math.abs(actual - expected) <= tolerance, "$what: expected $expected, got $actual")
}

internal fun assertSame(expected: ByteArray, actual: ByteArray, what: String) =
    assertEquals(expected.toList(), actual.toList(), what)
