package io.github.andersonkxiass.fractalgen3.remote.design

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** A small indicator lamp. */
@Composable
fun Lamp(color: Color, lit: Boolean = true, modifier: Modifier = Modifier, diameter: Dp = 9.dp) {
    Canvas(modifier.size(diameter)) {
        val r = size.minDimension / 2
        if (lit) glow(color, center, r * 2.8f)
        drawCircle(if (lit) color else Palette.unlit, r)
        if (lit) drawCircle(Color.White.copy(alpha = 0.65f), r * 0.4f)
    }
}

/** The lit window's bezel: a frame sunk into the panel. */
private fun DrawScope.bezel() {
    drawRoundRect(
        Brush.verticalGradient(listOf(Color(0xFF353535), Color(0xFF4C4744))),
        cornerRadius = CornerRadius(5.dp.toPx()),
    )
    drawRoundRect(
        Brush.verticalGradient(listOf(Palette.edgeDark, Palette.edgeLight)),
        cornerRadius = CornerRadius(5.dp.toPx()),
        style = Stroke(1.dp.toPx()),
    )
}

/**
 * A backlit window: dark when nothing is connected, full amber when it is, red for an
 * alarm. Readable from across the room by colour alone.
 *
 * @param light 0..1, how brightly it is lit.
 */
@Composable
fun AmberDisplay(title: String, detail: String?, light: Float, alarm: Boolean, modifier: Modifier = Modifier) {
    val l = light.coerceIn(0f, 1f)
    val dark = Color(0xFF33231A)
    val core = lerp(Color(0xFF4A3222), if (alarm) Color(0xFFFFE3D6) else Palette.amberCore, l)
    val mid = lerp(dark, if (alarm) Color(0xFFFF8A66) else Palette.amber, l)
    val edge = lerp(dark, if (alarm) Color(0xFFE2452B) else Palette.amberEdge, l)
    val deep = lerp(Color(0xFF241812), if (alarm) Color(0xFF8E1D10) else Palette.amberDeep, l)
    // Dark ink on a lit window, lit letters on a dark one.
    val ink = if (l > 0.4f) Palette.amberInk else Color(0xFFE7A868)
    Box(
        modifier
            .fillMaxWidth()
            .height(118.dp)
            .drawBehind {
                // What the window spills on the panel below it.
                glow(edge, Offset(center.x, size.height), minOf(size.width * 0.42f, size.height), l * 0.8f)
                bezel()
            }
            .padding(9.dp)
            .drawBehind {
                val r = CornerRadius(3.dp.toPx())
                drawRoundRect(Brush.verticalGradient(0f to edge, 0.5f to mid, 0.75f to edge, 1f to deep), cornerRadius = r)
                drawRoundRect(
                    Brush.radialGradient(
                        listOf(core, core.copy(alpha = 0.55f), Color.Transparent),
                        center,
                        size.width * (0.22f + 0.2f * l),
                    ),
                    cornerRadius = r,
                )
                drawRoundRect(Color.White.copy(alpha = 0.12f + 0.25f * l), cornerRadius = r, style = Stroke(1.dp.toPx()))
            },
        contentAlignment = Alignment.Center,
    ) {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Printed(title, size = 33.sp, color = ink)
            detail?.let { Printed(it, size = 17.sp, color = ink) }
        }
    }
}
