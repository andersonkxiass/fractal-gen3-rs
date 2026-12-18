package io.github.andersonkxiass.fractalgen3.remote.design

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.roundToInt
import kotlin.math.sin

/** The knob's travel: from lower left, over the top, to lower right. */
private const val KNOB_START = 135f
private const val KNOB_SWEEP = 270f

/** How far to drag for the whole range. */
private val KNOB_TRAVEL = 220.dp

fun formatDb(db: Float): String {
    val tenths = (db * 10).roundToInt()
    val sign = if (tenths > 0) "+" else if (tenths < 0) "−" else ""
    return "$sign${abs(tenths) / 10}.${abs(tenths) % 10} dB"
}

/**
 * A rotary control. Drag up or right to raise it, double-click to go back to [default],
 * arrow keys for one [step] at a time. The tick at [default] lights when the knob is on it.
 * The value shown under it comes from [format]: "6.5", "375 ms", "+2.0 dB".
 *
 * @param warmth 0..1, amber light from a display above falling on the cap.
 */
@Composable
fun Knob(
    label: String,
    value: Float,
    range: ClosedFloatingPointRange<Float>,
    onChange: (Float) -> Unit,
    modifier: Modifier = Modifier,
    diameter: Dp = 128.dp,
    default: Float = range.start,
    step: Float = (range.endInclusive - range.start) / 100f,
    format: (Float) -> String = ::formatDb,
    enabled: Boolean = true,
    warmth: Float = 0f,
) {
    val current by rememberUpdatedState(value)
    val change by rememberUpdatedState(onChange)
    val interactions = remember { MutableInteractionSource() }
    val focused by interactions.collectIsFocusedAsState()

    fun set(to: Float) {
        if (enabled) change(to.coerceIn(range))
    }

    Column(
        modifier.alpha(if (enabled) 1f else 0.45f),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Printed(label, size = 17.sp, color = Palette.text)
        Canvas(
            Modifier
                .size(diameter)
                .semantics {
                    contentDescription = label
                    stateDescription = format(value)
                    progressBarRangeInfo = ProgressBarRangeInfo(value, range)
                    setProgress { set(it); true }
                }
                .onKeyEvent { e ->
                    val by = when (e.key) {
                        Key.DirectionUp, Key.DirectionRight -> step
                        Key.DirectionDown, Key.DirectionLeft -> -step
                        else -> return@onKeyEvent false
                    }
                    if (e.type == KeyEventType.KeyDown) set(current + by)
                    true
                }
                .focusable(enabled, interactionSource = interactions)
                .pointerInput(range, default, enabled) { detectTapGestures(onDoubleTap = { set(default) }) }
                .pointerInput(range, enabled) {
                    // Counted here, not from [value]: the value comes back from the unit a
                    // moment later, and quick drags would lose the steps in between.
                    var dragged = 0f
                    detectDragGestures(onDragStart = { dragged = current }) { event, by ->
                        event.consume()
                        val span = range.endInclusive - range.start
                        dragged = (dragged + (by.x - by.y) / KNOB_TRAVEL.toPx() * span).coerceIn(range)
                        set(dragged)
                    }
                },
        ) {
            val span = range.endInclusive - range.start
            drawScale(home = (default - range.start) / span, atHome = abs(value - default) < span / 400f)
            drawCap((value.coerceIn(range) - range.start) / span, warmth)
            if (focused) drawCircle(Palette.lamp, size.minDimension * 0.40f, style = Stroke(1.5.dp.toPx()))
        }
        Printed(format(value), size = 17.sp, color = Palette.text, caps = false)
    }
}

private fun DrawScope.onCircle(degrees: Float, radius: Float): Offset {
    val a = degrees * PI.toFloat() / 180f
    return center + Offset(cos(a) * radius, sin(a) * radius)
}

private fun DrawScope.drawScale(home: Float, atHome: Boolean) {
    val r = size.minDimension / 2
    val ring = r * 0.83f
    drawArc(
        Palette.line,
        KNOB_START,
        KNOB_SWEEP,
        useCenter = false,
        topLeft = center - Offset(ring, ring),
        size = Size(ring * 2, ring * 2),
        style = Stroke(1.dp.toPx()),
    )
    val steps = 20
    for (i in 0..steps) {
        val major = i % 5 == 0
        val at = KNOB_START + KNOB_SWEEP * i / steps
        drawLine(
            if (major) Palette.textDim else Palette.line,
            onCircle(at, r * 0.87f),
            onCircle(at, r * if (major) 0.97f else 0.91f),
            (if (major) 1.5.dp else 1.dp).toPx(),
        )
    }
    val at = KNOB_START + KNOB_SWEEP * home.coerceIn(0f, 1f)
    if (atHome) glow(Palette.good, onCircle(at, r * 0.92f), r * 0.2f)
    drawLine(
        if (atHome) Palette.good else Palette.text,
        onCircle(at, r * 0.86f),
        onCircle(at, r * 0.99f),
        2.5.dp.toPx(),
        StrokeCap.Round,
    )
}

private fun DrawScope.drawCap(fraction: Float, warmth: Float) {
    val r = size.minDimension / 2
    val skirt = r * 0.74f
    val cap = r * 0.64f
    // Shadow falls downwards: the light is above.
    val below = center + Offset(0f, r * 0.16f)
    drawCircle(
        Brush.radialGradient(0.6f to Color(0xB3000000), 1f to Color.Transparent, center = below, radius = r * 0.86f),
        r * 0.86f,
        below,
    )
    drawCircle(Brush.verticalGradient(listOf(Color(0xFF3B3B3B), Color(0xFF1C1C1C)), center.y - skirt, center.y + skirt), skirt)
    if (warmth > 0f) {
        drawCircle(
            Brush.verticalGradient(
                listOf(Color.Transparent, Palette.amberEdge.copy(alpha = 0.55f * warmth), Color.Transparent),
                center.y - skirt,
                center.y + skirt,
            ),
            skirt,
        )
    }
    drawCircle(
        Brush.verticalGradient(
            listOf(
                lerp(Color(0xFF8A8A8A), Color(0xFFD9BD86), warmth),
                lerp(Color(0xFF666666), Color(0xFF7D7365), warmth),
                Color(0xFF474747),
            ),
            center.y - cap,
            center.y + cap,
        ),
        cap,
    )
    drawCircle(
        Brush.verticalGradient(listOf(Color(0x66FFFFFF), Color.Transparent), center.y - cap, center.y),
        cap - 0.5.dp.toPx(),
        style = Stroke(1.dp.toPx()),
    )
    val at = KNOB_START + KNOB_SWEEP * fraction
    drawLine(Color(0xFFF4F2EE), onCircle(at, cap * 0.62f), onCircle(at, cap * 0.9f), 4.dp.toPx(), StrokeCap.Round)
}

/** A rocker that lights when it is on. [marked] prints OFF above it and ON below. */
@Composable
fun Rocker(
    label: String,
    on: Boolean,
    onChange: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    marked: Boolean = true,
    width: Dp = 34.dp,
    height: Dp = 70.dp,
) {
    val interactions = remember { MutableInteractionSource() }
    val focused by interactions.collectIsFocusedAsState()
    Column(
        modifier
            .alpha(if (enabled) 1f else 0.45f)
            .toggleable(on, interactions, indication = null, enabled = enabled, role = Role.Switch, onValueChange = onChange)
            .semantics { contentDescription = label },
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        if (marked) Printed("Off", size = 17.sp, color = if (on) Palette.textDim else Palette.text)
        Canvas(Modifier.size(width, height)) {
            val r = CornerRadius(5.dp.toPx())
            if (on) glow(Palette.lamp, Offset(center.x, size.height), size.width * 0.9f, 0.5f)
            drawRoundRect(Color(0xFF0D0D0D), cornerRadius = r)
            val inset = 2.dp.toPx()
            val half = size.height / 2 - inset
            val face = Size(size.width - inset * 2, half)
            // The half that is pressed in is darker; the raised half catches the light.
            val raised = Brush.verticalGradient(listOf(Color(0xFF6A6A6A), Color(0xFF4A4A4A)), inset, size.height / 2)
            val pressed = Brush.verticalGradient(listOf(Color(0xFF2B2B2B), Color(0xFF3A3A3A)), inset, size.height / 2)
            val lower = Brush.verticalGradient(
                if (on) listOf(Color(0xFF2E2C24), Color(0xFF3E3A28)) else listOf(Color(0xFF484848), Color(0xFF5C5C5C)),
                size.height / 2,
                size.height,
            )
            drawRoundRect(if (on) raised else pressed, Offset(inset, inset), face, r)
            drawRoundRect(lower, Offset(inset, size.height / 2), face, r)
            if (on) {
                drawRect(
                    Brush.verticalGradient(listOf(Color.Transparent, Palette.lamp.copy(alpha = 0.5f)), inset, size.height / 2),
                    Offset(inset, size.height * 0.2f),
                    Size(face.width, size.height * 0.3f),
                )
            }
            drawRoundRect(
                if (focused) Palette.lamp else if (on) Palette.lamp.copy(alpha = 0.7f) else Palette.line,
                cornerRadius = r,
                style = Stroke((if (focused) 2.dp else 1.dp).toPx()),
            )
        }
        if (marked) Printed("On", size = 17.sp, color = if (on) Palette.lamp else Palette.textDim)
    }
}

/** A round push button with a lamp in it. One of a group; the lit one is the choice. */
@Composable
fun LampButton(label: String, selected: Boolean, onClick: () -> Unit, modifier: Modifier = Modifier, diameter: Dp = 34.dp) {
    val interactions = remember { MutableInteractionSource() }
    val focused by interactions.collectIsFocusedAsState()
    Column(
        modifier
            .widthIn(min = diameter + 6.dp)
            .selectable(selected, interactions, indication = null, role = Role.RadioButton, onClick = onClick),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(5.dp),
    ) {
        Canvas(Modifier.size(diameter)) {
            val r = size.minDimension / 2
            drawCircle(Color(0xFF0C0C0C), r)
            val face = r * 0.86f
            drawCircle(
                Brush.verticalGradient(listOf(Color(0xFF333333), Color(0xFF5E5E5E)), center.y - face, center.y + face),
                face,
            )
            drawCircle(
                Brush.verticalGradient(listOf(Color(0x80FFFFFF), Color.Transparent), center.y - face, center.y),
                face,
                style = Stroke(1.dp.toPx()),
            )
            if (selected) {
                drawCircle(
                    Brush.radialGradient(
                        listOf(Palette.lamp.copy(alpha = 0.75f), Color.Transparent),
                        center + Offset(0f, face * 0.4f),
                        face,
                    ),
                    face,
                )
                drawCircle(Color(0xFFFFF4C8), r * 0.17f)
            } else {
                drawCircle(Color(0xFF909090), r * 0.1f)
            }
            if (focused) drawCircle(Palette.lamp, r - 1.dp.toPx(), style = Stroke(2.dp.toPx()))
        }
        Printed(label, size = 15.sp, color = if (selected) Palette.lamp else Palette.textDim)
    }
}
