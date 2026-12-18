package io.github.andersonkxiass.fractalgen3.remote

import io.github.andersonkxiass.fractalgen3.Fm3
import io.github.andersonkxiass.fractalgen3.unitPorts
import java.awt.FileDialog
import java.awt.Frame
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Reaches a unit through its USB serial port. The port is exclusive: close other editors first. */
class DesktopUnitAccess : UnitAccess {
    override suspend fun open(): UnitLink = withContext(Dispatchers.IO) {
        val port = unitPorts().firstOrNull() ?: error("No unit found. Connect it over USB.")
        UnitLink(Fm3.openSerial(port))
    }
}

/** Native file dialogs. */
class DesktopFileAccess(private val window: () -> Frame?) : FileAccess {
    override suspend fun openSyx(): ByteArray? {
        val file = choose("Write a .syx file", FileDialog.LOAD, null) ?: return null
        return withContext(Dispatchers.IO) { file.readBytes() }
    }

    override suspend fun save(suggestedName: String, bytes: ByteArray): Boolean {
        val file = choose("Export preset", FileDialog.SAVE, suggestedName) ?: return false
        withContext(Dispatchers.IO) { file.writeBytes(bytes) }
        return true
    }

    override suspend fun keepBackup(fileName: String, bytes: ByteArray): String = withContext(Dispatchers.IO) {
        val dir = File(System.getProperty("user.home"), "Documents/FM3 Remote/Backups").apply { mkdirs() }
        val file = File(dir, fileName)
        file.writeBytes(bytes)
        file.path
    }

    private fun choose(title: String, mode: Int, name: String?): File? {
        val dialog = FileDialog(window(), title, mode)
        if (mode == FileDialog.LOAD) dialog.setFilenameFilter { _, n -> n.endsWith(".syx", ignoreCase = true) }
        name?.let { dialog.file = it }
        dialog.isVisible = true
        return dialog.file?.let { File(dialog.directory, it) }
    }
}
