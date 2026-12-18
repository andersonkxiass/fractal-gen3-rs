package io.github.andersonkxiass.fractalgen3.remote

import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Window
import androidx.compose.ui.window.application
import androidx.compose.ui.window.rememberWindowState

fun main() = application {
    Window(
        onCloseRequest = ::exitApplication,
        title = "FM3 Remote",
        state = rememberWindowState(width = 1120.dp, height = 900.dp),
    ) {
        val scope = rememberCoroutineScope()
        val controller = remember { RemoteController(scope, DesktopUnitAccess(), DesktopFileAccess { window }) }
        DisposableEffect(Unit) {
            controller.connect()
            onDispose { controller.disconnected("Closed") }
        }
        RemoteApp(controller, labelFont)
    }
}
