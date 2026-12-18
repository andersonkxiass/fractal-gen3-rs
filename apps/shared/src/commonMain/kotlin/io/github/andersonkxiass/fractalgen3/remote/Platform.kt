package io.github.andersonkxiass.fractalgen3.remote

import io.github.andersonkxiass.fractalgen3.Fm3

/** An open connection to a unit. Closing it releases the port. */
class UnitLink(val fm3: Fm3, private val release: () -> Unit = {}) : AutoCloseable {
    override fun close() {
        fm3.close()
        release()
    }
}

/** How a platform reaches a unit: USB host on Android, a serial port on desktop. */
interface UnitAccess {
    /** Opens the first unit found, asking for access if the platform needs it. Throws with a readable message. */
    suspend fun open(): UnitLink
}

/** How a platform lets the user pick files. */
interface FileAccess {
    /** Lets the user pick a .syx file; null if cancelled. */
    suspend fun openSyx(): ByteArray?

    /** Lets the user choose where to save; false if cancelled. */
    suspend fun save(suggestedName: String, bytes: ByteArray): Boolean

    /** Keeps a backup in the app's own folder, without asking. Returns where it went. */
    suspend fun keepBackup(fileName: String, bytes: ByteArray): String
}
