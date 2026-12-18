package io.github.andersonkxiass.fractalgen3.remote

import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.platform.SystemFont
import org.jetbrains.skia.FontMgr

/** Condensed faces macOS ships, best first. Used from the system, so none is bundled. */
private val CONDENSED = listOf("DIN Condensed", "Avenir Next Condensed")

/** The face for printed labels on desktop systems. */
@OptIn(ExperimentalTextApi::class)
val labelFont: FontFamily by lazy {
    CONDENSED.firstOrNull { FontMgr.default.matchFamily(it).count() > 0 }
        ?.let { FontFamily(SystemFont(it, FontWeight.Bold)) }
        ?: FontFamily.Default
}
