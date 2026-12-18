package io.github.andersonkxiass.fractalgen3.remote

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.hardware.usb.UsbManager
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.ContextCompat
import io.github.andersonkxiass.fractalgen3.Fm3
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** USB vendor id of the units this app talks to. */
const val UNIT_VENDOR_ID = 9318

/** Reaches a unit through Android's USB host API, asking the user for access the first time. */
class AndroidUnitAccess(private val context: Context) : UnitAccess {
    private val usb = context.getSystemService(UsbManager::class.java)

    override suspend fun open(): UnitLink {
        val device = usb.deviceList.values.firstOrNull { it.vendorId == UNIT_VENDOR_ID }
            ?: error("No unit found. Plug it in with a USB-C OTG cable.")
        if (!usb.hasPermission(device) && !requestPermission(device)) error("USB access was not allowed")
        val transport = withContext(Dispatchers.IO) { UsbSerialTransport.open(usb, device) }
        return UnitLink(Fm3(transport)) { transport.close() }
    }

    private suspend fun requestPermission(device: android.hardware.usb.UsbDevice): Boolean {
        val action = "${context.packageName}.USB_PERMISSION"
        val answer = CompletableDeferred<Boolean>()
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(c: Context, intent: Intent) {
                answer.complete(intent.getBooleanExtra(UsbManager.EXTRA_PERMISSION_GRANTED, false))
            }
        }
        ContextCompat.registerReceiver(context, receiver, IntentFilter(action), ContextCompat.RECEIVER_NOT_EXPORTED)
        try {
            val intent = Intent(action).setPackage(context.packageName)
            usb.requestPermission(device, PendingIntent.getBroadcast(context, 0, intent, PendingIntent.FLAG_MUTABLE))
            return answer.await()
        } finally {
            context.unregisterReceiver(receiver)
        }
    }
}

/** The system document picker. Create it in the activity's onCreate. */
class AndroidFileAccess(private val activity: ComponentActivity) : FileAccess {
    private var opened: CompletableDeferred<android.net.Uri?>? = null
    private var created: CompletableDeferred<android.net.Uri?>? = null

    private val openLauncher = activity.registerForActivityResult(ActivityResultContracts.OpenDocument()) {
        opened?.complete(it)
    }
    private val createLauncher =
        activity.registerForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) {
            created?.complete(it)
        }

    override suspend fun openSyx(): ByteArray? {
        val result = CompletableDeferred<android.net.Uri?>().also { opened = it }
        openLauncher.launch(arrayOf("*/*"))
        val uri = result.await() ?: return null
        return withContext(Dispatchers.IO) {
            activity.contentResolver.openInputStream(uri)?.use { it.readBytes() }
        }
    }

    override suspend fun save(suggestedName: String, bytes: ByteArray): Boolean {
        val result = CompletableDeferred<android.net.Uri?>().also { created = it }
        createLauncher.launch(suggestedName)
        val uri = result.await() ?: return false
        withContext(Dispatchers.IO) {
            activity.contentResolver.openOutputStream(uri)?.use { it.write(bytes) } ?: error("cannot write the file")
        }
        return true
    }

    override suspend fun keepBackup(fileName: String, bytes: ByteArray): String = withContext(Dispatchers.IO) {
        val dir = (activity.getExternalFilesDir("backups") ?: java.io.File(activity.filesDir, "backups")).apply { mkdirs() }
        val file = java.io.File(dir, fileName)
        file.writeBytes(bytes)
        file.path
    }
}
