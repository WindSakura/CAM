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
import cam.resources.misans_bold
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
    val field: Color,
    val success: Color,
    val danger: Color,
    val dark: Boolean,
)

val LocalCamColors = staticCompositionLocalOf {
    CamColors(
        canvas = Color(0xFFF7F7F7),
        panel = Color.White,
        ink = Color(0xFF1A1A1A),
        muted = Color(0xFF666666),
        accent = Color(0xFF0A59F7),
        onAccent = Color.White,
        selected = Color(0xFFE8F0FE),
        line = Color(0xFFE5E5E5),
        field = Color(0xFFF2F2F2),
        success = Color(0xFF2E7D32),
        danger = Color(0xFFD32F2F),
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
    caption = caption.copy(fontFamily = font, fontSynthesis = FontSynthesis.None),
)

@Composable
fun CamTheme(mode: String, content: @Composable () -> Unit) {
    val systemDark = isSystemInDarkTheme()
    val dark = mode == "dark" || (mode != "light" && systemDark)
    val couiColors = if (dark) darkColorScheme() else lightColorScheme()
    val font = FontFamily(
        Font(Res.font.misans_regular, weight = FontWeight.Normal),
        Font(Res.font.misans_medium, weight = FontWeight.Medium),
        Font(Res.font.misans_semibold, weight = FontWeight.SemiBold),
        Font(Res.font.misans_bold, weight = FontWeight.Bold),
    )
    val textStyles = remember(font) { defaultTextStyles().withFont(font) }

    COUITheme(colors = couiColors, textStyles = textStyles) {
        val scheme = COUITheme.colorScheme
        val semantic = remember(scheme, dark) {
            CamColors(
                canvas = scheme.backgroundWithCard,
                panel = scheme.cardBackground,
                ink = scheme.labelPrimary,
                muted = scheme.labelSecondary,
                accent = scheme.primary,
                onAccent = scheme.onPrimary,
                selected = scheme.primary.copy(alpha = if (dark) 0.22f else 0.12f),
                line = scheme.divider,
                field = if (dark) Color(0xFF2C2C2E) else Color(0xFFF2F3F5),
                success = scheme.success,
                danger = scheme.error,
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
