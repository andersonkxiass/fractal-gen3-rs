package io.github.andersonkxiass.fractalgen3.remote.design

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Canvas
import androidx.compose.ui.graphics.ClipOp
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.ImageShader
import androidx.compose.ui.graphics.Paint
import androidx.compose.ui.graphics.ShaderBrush
import androidx.compose.ui.graphics.TileMode
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.random.Random

/** The whole front panel: brushed charcoal, lit from above, with a fine grain. */
@Composable
fun Modifier.faceplate(): Modifier {
    val grain = remember { ShaderBrush(ImageShader(grainTile(), TileMode.Repeated, TileMode.Repeated)) }
    return drawWithCache {
        val base = Brush.verticalGradient(listOf(Palette.plate, Palette.plateBottom))
        val light = Brush.radialGradient(
            listOf(Palette.plateTop, Color.Transparent),
            center = Offset(size.width / 2, 0f),
            radius = size.width * 0.6f,
        )
        onDrawBehind {
            drawRect(base)
            drawRect(light)
            drawRect(grain)
        }
    }
}

/** Seeded, so the panel (and its screenshot) looks the same every time. */
private fun grainTile(side: Int = 160): ImageBitmap {
    val tile = ImageBitmap(side, side)
    val canvas = Canvas(tile)
    val paint = Paint()
    val random = Random(7)
    for (y in 0 until side) for (x in 0 until side) {
        val v = random.nextFloat() - 0.5f
        paint.color = (if (v > 0) Color.White else Color.Black).copy(alpha = kotlin.math.abs(v) * 0.07f)
        canvas.drawRect(Rect(x.toFloat(), y.toFloat(), x + 1f, y + 1f), paint)
    }
    return tile
}

/** A module set into the faceplate. Holds one [EngravedFrame]. */
fun Modifier.recessed(corner: Dp = 14.dp): Modifier = drawBehind {
    val r = CornerRadius(corner.toPx())
    drawRoundRect(
        Brush.verticalGradient(
            0f to Color(0xFF2C2C2C),
            0.06f to Color(0xFF474747),
            0.5f to Color(0xFF3A3A3A),
            1f to Color(0xFF2A2A2A),
        ),
        cornerRadius = r,
    )
    edge(r)
}

/** A hole cut in the panel: fields, meters, switch wells. */
fun Modifier.well(corner: Dp = 6.dp, color: Color = Palette.well): Modifier = drawBehind {
    val r = CornerRadius(corner.toPx())
    drawRoundRect(color, cornerRadius = r)
    drawRoundRect(
        Brush.verticalGradient(0f to Palette.edgeDark, 0.25f to Color.Transparent),
        cornerRadius = r,
    )
    edge(r)
}

private fun DrawScope.edge(r: CornerRadius) {
    drawRoundRect(
        Brush.verticalGradient(listOf(Palette.edgeDark, Palette.edgeLight)),
        cornerRadius = r,
        style = Stroke(1.dp.toPx()),
    )
}

/** A printed outline with its title sitting in a gap in the top line. */
@Composable
fun EngravedFrame(
    title: String,
    modifier: Modifier = Modifier,
    content: @Composable ColumnScope.() -> Unit,
) {
    val style = printedStyle(23.sp)
    val measurer = rememberTextMeasurer()
    val titleWidth = remember(title, style) { measurer.measure(title.uppercase(), style).size.width }
    Box(
        modifier.drawBehind {
            val top = 15.dp.toPx()
            val gap = titleWidth / 2f + 14.dp.toPx()
            clipRect(center.x - gap, 0f, center.x + gap, top * 2, ClipOp.Difference) {
                drawRoundRect(
                    Brush.verticalGradient(listOf(Palette.line, Palette.line.copy(alpha = 0.35f))),
                    topLeft = Offset(0f, top),
                    size = Size(size.width, size.height - top),
                    cornerRadius = CornerRadius(10.dp.toPx()),
                    style = Stroke(1.dp.toPx()),
                )
            }
        },
    ) {
        Printed(title, Modifier.align(Alignment.TopCenter), size = 23.sp, color = Palette.text)
        Column(
            Modifier.fillMaxWidth().padding(start = 18.dp, end = 18.dp, top = 42.dp, bottom = 18.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
            content = content,
        )
    }
}

/** A soft spot of light, for lamps and for what they spill on the panel. */
internal fun DrawScope.glow(color: Color, center: Offset, radius: Float, strength: Float = 1f) {
    if (strength <= 0f || radius <= 0f) return
    drawCircle(
        Brush.radialGradient(
            0f to color.copy(alpha = 0.55f * strength),
            0.4f to color.copy(alpha = 0.2f * strength),
            1f to Color.Transparent,
            center = center,
            radius = radius,
        ),
        radius,
        center,
    )
}
