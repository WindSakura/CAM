package cam

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontSynthesis
import androidx.compose.ui.text.font.FontWeight
import cam.resources.Res
import cam.resources.misans_medium
import cam.resources.misans_regular
import cam.resources.misans_semibold
import io.github.suqi8.coui.kmp.theme.COUITheme
import io.github.suqi8.coui.kmp.theme.LocalContentColor
import io.github.suqi8.coui.kmp.theme.TextStyles
import io.github.suqi8.coui.kmp.theme.darkColorScheme
import io.github.suqi8.coui.kmp.theme.defaultTextStyles
import io.github.suqi8.coui.kmp.theme.lightColorScheme
import org.jetbrains.compose.resources.Font

@Immutable
data class CamColors(
    val canvas: Color,
    val panel: Color,
    val ink: Color,
    val muted: Color,
    val accent: Color,
    val onAccent: Color,
    val selected: Color,
    val line: Color,
    val outline: Color,
    val field: Color,
    val fieldLine: Color,
    val fieldLabel: Color,
    val success: Color,
    val successContainer: Color,
    val danger: Color,
    val dangerContainer: Color,
    val dark: Boolean,
)

private fun opaqueOver(foreground: Color, alpha: Float, background: Color): Color = Color(
    red = foreground.red * alpha + background.red * (1f - alpha),
    green = foreground.green * alpha + background.green * (1f - alpha),
    blue = foreground.blue * alpha + background.blue * (1f - alpha),
)

private fun camColorScheme(dark: Boolean) = (if (dark) darkColorScheme() else lightColorScheme()).let { base ->
    val accent = if (dark) Color(0xFF5C9DFF) else Color(0xFF0062CC)
    val onAccent = if (dark) Color(0xFF001A33) else Color.White
    val secondary = if (dark) Color(0x99FFFFFF) else Color(0x99000000)
    val disabledControl = if (dark) Color(0x7AFFFFFF) else Color(0x7A000000)
    base.copy(
        primary = accent,
        onPrimary = onAccent,
        primaryText = accent,
        labelTheme = accent,
        link = accent,
        containerTheme = accent,
        containerThemeHalftone = accent.copy(alpha = if (dark) 0.40f else 0.26f),
        secondary = accent.copy(alpha = if (dark) 0.25f else 0.12f),
        error = if (dark) base.error else Color(0xFFB3261E),
        success = if (dark) Color(0xFF35C448) else Color(0xFF0A731A),
        labelSecondary = secondary,
        labelTertiary = secondary,
        outline = if (dark) Color(0x70FFFFFF) else Color(0x80000000),
        focusOutline = accent,
        disabledNeutral = secondary,
        disabledTextFieldBorder = disabledControl,
        quarternaryNeutral = disabledControl,
    )
}

val LocalCamColors = staticCompositionLocalOf {
    val light = camColorScheme(dark = false)
    CamColors(
        canvas = light.backgroundWithCard,
        panel = light.cardBackground,
        ink = light.labelPrimary,
        muted = light.labelSecondary,
        accent = light.primary,
        onAccent = light.onPrimary,
        selected = opaqueOver(light.primary, 0.12f, Color.White),
        line = light.divider,
        outline = light.outline,
        field = Color(0xFFF2F3F4),
        fieldLine = Color(0xFF858585),
        fieldLabel = Color(0xFF5F6368),
        success = light.success,
        successContainer = opaqueOver(light.success, 0.12f, Color.White),
        danger = light.error,
        dangerContainer = opaqueOver(light.error, 0.10f, Color.White),
        dark = false,
    )
}

private fun TextStyles.withFont(font: FontFamily): TextStyles = defaultTextStyles(
    displayL = displayL.copy(fontFamily = font, fontSynthesis = FontSynthesis.None),
    display = display.copy(fontFamily = font, fontSynthesis = FontSynthesis.None),
    displayM = displayM.copy(fontFamily = font, fontSynthesis = FontSynthesis.None),
    displayS = displayS.copy(fontFamily = font, fontSynthesis = FontSynthesis.None),
    displayXS = displayXS.copy(fontFamily = font, fontSynthesis = FontSynthesis.None),
    headlineL = headlineL.copy(fontFamily = font, fontSynthesis = FontSynthesis.None),
    headlineM = headlineM.copy(fontFamily = font, fontSynthesis = FontSynthesis.None),
    headlineS = headlineS.copy(fontFamily = font, fontSynthesis = FontSynthesis.None),
    headlineXS = headlineXS.copy(fontFamily = font, fontSynthesis = FontSynthesis.None),
    bodyXL = bodyXL.copy(fontFamily = font, fontSynthesis = FontSynthesis.None),
    bodyL = bodyL.copy(fontFamily = font, fontSynthesis = FontSynthesis.None),
    bodyM = bodyM.copy(fontFamily = font, fontSynthesis = FontSynthesis.None),
    bodyS = bodyS.copy(fontFamily = font, fontSynthesis = FontSynthesis.None),
    bodyXS = bodyXS.copy(fontFamily = font, fontSynthesis = FontSynthesis.None),
    buttonL = buttonL.copy(fontFamily = font, fontSynthesis = FontSynthesis.None),
    buttonM = buttonM.copy(fontFamily = font, fontSynthesis = FontSynthesis.None),
    buttonS = buttonS.copy(fontFamily = font, fontSynthesis = FontSynthesis.None),
    description = description.copy(fontFamily = font, fontSynthesis = FontSynthesis.None),
    caption = caption.copy(fontFamily = font, fontSynthesis = FontSynthesis.None),
    tag = tag.copy(fontFamily = font, fontSynthesis = FontSynthesis.None),
)

@Composable
fun CamTheme(mode: String, content: @Composable () -> Unit) {
    val systemDark = isSystemInDarkTheme()
    val dark = mode == "dark" || (mode != "light" && systemDark)
    val couiColors = remember(dark) { camColorScheme(dark) }
    val regular = Font(Res.font.misans_regular, weight = FontWeight.Normal)
    val medium = Font(Res.font.misans_medium, weight = FontWeight.Medium)
    val semibold = Font(Res.font.misans_semibold, weight = FontWeight.SemiBold)
    val font = remember(regular, medium, semibold) { FontFamily(regular, medium, semibold) }
    val textStyles = remember(font) { defaultTextStyles().withFont(font) }

    COUITheme(colors = couiColors, textStyles = textStyles) {
        val scheme = COUITheme.colorScheme
        val semantic = remember(scheme, dark) {
            val cardBase = if (dark) Color(0xFF1A1A1A) else Color.White
            CamColors(
                canvas = scheme.backgroundWithCard,
                panel = scheme.cardBackground,
                ink = scheme.labelPrimary,
                muted = scheme.labelSecondary,
                accent = scheme.primary,
                onAccent = scheme.onPrimary,
                selected = opaqueOver(scheme.primary, if (dark) 0.20f else 0.12f, cardBase),
                line = scheme.divider,
                outline = scheme.outline,
                field = if (dark) Color(0xFF202020) else Color(0xFFF2F3F4),
                fieldLine = if (dark) Color(0xFF767676) else Color(0xFF858585),
                fieldLabel = if (dark) Color(0xFFA3A3A3) else Color(0xFF5F6368),
                success = scheme.success,
                successContainer = opaqueOver(scheme.success, if (dark) 0.20f else 0.12f, cardBase),
                danger = scheme.error,
                dangerContainer = opaqueOver(scheme.error, if (dark) 0.18f else 0.10f, cardBase),
                dark = dark,
            )
        }
        CompositionLocalProvider(
            LocalCamColors provides semantic,
            LocalContentColor provides semantic.ink,
        ) {
            content()
        }
    }
}
