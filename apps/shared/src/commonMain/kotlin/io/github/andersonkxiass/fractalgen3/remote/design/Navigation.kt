package io.github.andersonkxiass.fractalgen3.remote.design

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog

/**
 * A row of printed choices in one well, the chosen one lit: the page switch on the
 * panel. Use it for the few places a screen can show, not for settings.
 */
@Composable
fun <T> Selector(options: List<T>, selected: T, label: (T) -> String, onSelect: (T) -> Unit, modifier: Modifier = Modifier) {
    Row(modifier.fillMaxWidth().well(8.dp).padding(4.dp).selectableGroup()) {
        options.forEach { option ->
            val on = option == selected
            Row(
                Modifier
                    .weight(1f)
                    .then(if (on) Modifier.recessed(6.dp) else Modifier)
                    .selectable(on, role = Role.Tab) { onSelect(option) }
                    .padding(vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
            ) {
                Lamp(Palette.lamp, lit = on, diameter = 7.dp)
                Printed(label(option), size = 18.sp, color = if (on) Palette.text else Palette.textDim)
            }
        }
    }
}

/**
 * A panel brought up over the screen for an occasional job: picking a preset, naming
 * a scene, confirming something that cannot be undone. [actions] sit at the bottom right.
 */
@Composable
fun PanelDialog(
    title: String,
    onDismiss: () -> Unit,
    actions: @Composable RowScope.() -> Unit = {},
    content: @Composable ColumnScope.() -> Unit,
) {
    Dialog(onDismissRequest = onDismiss) {
        Box(Modifier.widthIn(max = 560.dp).fillMaxWidth().faceplate().recessed().padding(14.dp)) {
            EngravedFrame(title) {
                content()
                Row(
                    Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
                    verticalAlignment = Alignment.CenterVertically,
                    content = actions,
                )
            }
        }
    }
}

/** A printed word that acts: quiet by default, [color] says what it does. */
@Composable
fun PrintedButton(text: String, color: Color, onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true) {
    Printed(
        text,
        modifier
            .selectable(false, enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 6.dp),
        size = 16.sp,
        color = if (enabled) color else Palette.unlit,
    )
}

/** The one action a place is for: printed in a lit well, so it is found first. */
@Composable
fun KeyButton(text: String, onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true, color: Color = Palette.lamp) {
    Box(
        modifier
            .well(8.dp)
            .selectable(false, enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(horizontal = 18.dp, vertical = 9.dp),
        contentAlignment = Alignment.Center,
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Lamp(color, lit = enabled, diameter = 7.dp)
            Printed(text, size = 17.sp, color = if (enabled) color else Palette.unlit)
        }
    }
}

/** Content with a column's worth of room, centred on wide screens. */
@Composable
fun Centered(maxWidth: androidx.compose.ui.unit.Dp, content: @Composable ColumnScope.() -> Unit) {
    Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.TopCenter) {
        Column(Modifier.widthIn(max = maxWidth).fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(16.dp), content = content)
    }
}
