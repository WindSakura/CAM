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
    val outline: Color,
    val field: Color,
    val success: Color,
    val successContainer: Color,
    val danger: Color,
    val dangerContainer: Color,
    val dark: Boolean,
)

val LocalCamColors = staticCompositionLocalOf {
    val light = lightColorScheme()
    CamColors(
        canvas = light.backgroundWithCard,
        panel = light.cardBackground,
        ink = light.labelPrimary,
        muted = light.labelSecondary,
        accent = light.primary,
        onAccent = light.onPrimary,
        selected = light.primary.copy(alpha = 0.12f),
        line = light.divider,
        outline = light.outline,
        field = light.container8,
        success = light.success,
        successContainer = light.success.copy(alpha = 0.12f),
        danger = light.error,
        dangerContainer = light.error.copy(alpha = 0.10f),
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
                selected = scheme.primary.copy(alpha = if (dark) 0.20f else 0.12f),
                line = scheme.divider,
                outline = scheme.outline,
                field = scheme.container8,
                success = scheme.success,
                successContainer = scheme.success.copy(alpha = if (dark) 0.20f else 0.12f),
                danger = scheme.error,
                dangerContainer = scheme.error.copy(alpha = if (dark) 0.18f else 0.10f),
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
