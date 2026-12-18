package io.github.andersonkxiass.fractalgen3.remote

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.hardware.usb.UsbManager
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.core.content.ContextCompat
import androidx.lifecycle.lifecycleScope

class MainActivity : ComponentActivity() {
    private lateinit var controller: RemoteController

    private val unplugged = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            controller.disconnected()
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        controller = RemoteController(lifecycleScope, AndroidUnitAccess(applicationContext), AndroidFileAccess(this))
        ContextCompat.registerReceiver(
            this, unplugged, IntentFilter(UsbManager.ACTION_USB_DEVICE_DETACHED), ContextCompat.RECEIVER_NOT_EXPORTED,
        )
        setContent { RemoteApp(controller) }
        controller.connect()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        if (intent.action == UsbManager.ACTION_USB_DEVICE_ATTACHED && !controller.connected) controller.connect()
    }

    override fun onDestroy() {
        unregisterReceiver(unplugged)
        if (isFinishing) controller.disconnected("Closed")
        super.onDestroy()
    }
}
