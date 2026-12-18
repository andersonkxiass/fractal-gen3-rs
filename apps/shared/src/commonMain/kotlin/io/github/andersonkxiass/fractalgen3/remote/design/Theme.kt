package io.github.andersonkxiass.fractalgen3.remote.design

import androidx.compose.foundation.layout.offset
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * Studio hardware: a matte charcoal faceplate lit from above, printed labels, and light
 * used only where something is on. If it glows, it is telling the player something.
 */
object Palette {
    // Faceplate, lit from the top.
    val plateTop = Color(0xFF4A4A4A)
    val plate = Color(0xFF333333)
    val plateBottom = Color(0xFF222222)

    // Edges: light catches the lower lip of a recess, shadow sits under the upper one.
    val line = Color(0xFF686868)
    val edgeLight = Color(0x2EFFFFFF)
    val edgeDark = Color(0x8C000000)
    val well = Color(0xFF1B1B1B)

    // Printing.
    val text = Color(0xFFE4E2DE)
    val textDim = Color(0xFFB0AEAA)

    // Lamps.
    val lamp = Color(0xFFFFD23F)
    val good = Color(0xFF8BEA6A)
    val warn = Color(0xFFFFB648)
    val bad = Color(0xFFFF7262)
    val unlit = Color(0xFF454545)

    // Amber display.
    val amberCore = Color(0xFFFFF6DC)
    val amber = Color(0xFFF8C25A)
    val amberEdge = Color(0xFFE08A3C)
    val amberDeep = Color(0xFFB04A18)
    val amberInk = Color(0xFF54300F)

    // Green scope.
    val scopeTop = Color(0xFF1D5A50)
    val scopeMid = Color(0xFF216459)
    val scopeBottom = Color(0xFF0C2B27)
    val scopeTrace = Color(0xFFA9F5B4)
}

/** The condensed face labels are printed in. Platform code supplies it; see [RemoteTheme]. */
val LocalLabelFont = staticCompositionLocalOf<FontFamily> { FontFamily.Default }

private val colors = darkColorScheme(
    primary = Palette.lamp,
    onPrimary = Color(0xFF1A1505),
    background = Palette.plate,
    onBackground = Palette.text,
    surface = Palette.plate,
    onSurface = Palette.text,
    onSurfaceVariant = Palette.textDim,
    surfaceContainer = Color(0xFF2B2B2B),
    outline = Palette.line,
    error = Palette.bad,
)

private val type = Typography(
    bodyMedium = TextStyle(fontSize = 13.sp, lineHeight = 18.sp),
    bodySmall = TextStyle(fontSize = 12.sp, lineHeight = 16.sp),
)

@Composable
fun RemoteTheme(labelFont: FontFamily = FontFamily.Default, content: @Composable () -> Unit) {
    MaterialTheme(colorScheme = colors, typography = type) {
        // Text with no colour of its own takes LocalContentColor, which is black unless a
        // Surface sets it - and this app draws on plain backgrounds.
        CompositionLocalProvider(
            LocalContentColor provides Palette.text,
            LocalLabelFont provides labelFont,
            content = content,
        )
    }
}

@Composable
fun printedStyle(size: TextUnit): TextStyle = TextStyle(
    fontFamily = LocalLabelFont.current,
    fontWeight = FontWeight.Bold,
    fontSize = size,
    letterSpacing = size * 0.05f,
)

/**
 * A label printed on the faceplate: condensed capitals.
 *
 * @param caps false for readings with a unit, which has its own case: dB, Hz, ms.
 */
@Composable
fun Printed(
    text: String,
    modifier: Modifier = Modifier,
    size: TextUnit = 15.sp,
    color: Color = Palette.textDim,
    align: TextAlign? = null,
    caps: Boolean = true,
) {
    // The condensed face sits high in its line; nudged to share a centre with its neighbours.
    val nudge = if (LocalLabelFont.current == FontFamily.Default) 0.dp else with(LocalDensity.current) { (size * 0.11f).toDp() }
    Text(
        if (caps) text.uppercase() else text,
        modifier.offset(y = nudge),
        color = color,
        style = printedStyle(size),
        textAlign = align,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
    )
}

/** A sentence for the player, in ordinary type: labels are printed, explanations are not. */
@Composable
fun Hint(text: String, modifier: Modifier = Modifier, color: Color = Palette.textDim, minLines: Int = 1) {
    Text(text, modifier, color = color, style = MaterialTheme.typography.bodySmall, minLines = minLines)
}
