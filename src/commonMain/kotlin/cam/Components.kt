package cam

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.triStateToggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import io.github.suqi8.coui.kmp.basic.*
import io.github.suqi8.coui.kmp.preference.SwitchPreference
import io.github.suqi8.coui.kmp.preference.WindowDropdownPreference
import io.github.suqi8.coui.kmp.squircle.SquircleShape
import io.github.suqi8.coui.kmp.theme.COUIRoundCorner
import io.github.suqi8.coui.kmp.theme.COUITheme

@Composable
fun CamIcon(name: String, modifier: Modifier = Modifier.size(22.dp), color: Color = LocalCamColors.current.accent) {
    Canvas(modifier) {
        val unit = size.minDimension / 24f
        val stroke = Stroke(1.65f * unit)
        fun at(x: Float, y: Float) = Offset(x * unit, y * unit)
        fun line(x: Float, y: Float, xx: Float, yy: Float) = drawLine(color, at(x, y), at(xx, yy), 1.65f * unit)
        when (name) {
            "folder", "structure" -> {
                val path = Path().apply {
                    moveTo(3f * unit, 7f * unit); lineTo(3f * unit, 19f * unit)
                    lineTo(21f * unit, 19f * unit); lineTo(21f * unit, 7f * unit)
                    lineTo(12f * unit, 7f * unit); lineTo(10f * unit, 4f * unit)
                    lineTo(3f * unit, 4f * unit); close()
                }
                drawPath(path, color, style = stroke)
            }
            "import", "card" -> {
                drawRoundRect(color, at(5f, 3f), Size(14f * unit, 18f * unit), CornerRadius(2f * unit), style = stroke)
                line(9f, 6f, 9f, 10f); line(12f, 6f, 12f, 10f); line(15f, 6f, 15f, 10f)
                line(9f, 16f, 15f, 16f)
            }
            "log", "file" -> {
                drawRoundRect(color, at(5f, 3f), Size(14f * unit, 18f * unit), CornerRadius(2f * unit), style = stroke)
                line(8f, 8f, 16f, 8f); line(8f, 12f, 16f, 12f); line(8f, 16f, 13f, 16f)
            }
            "settings" -> {
                line(4f, 6f, 20f, 6f); line(4f, 12f, 20f, 12f); line(4f, 18f, 20f, 18f)
                drawCircle(color, 2.5f * unit, at(9f, 6f))
                drawCircle(color, 2.5f * unit, at(16f, 12f))
                drawCircle(color, 2.5f * unit, at(11f, 18f))
            }
            "check" -> { line(5f, 12f, 10f, 17f); line(10f, 17f, 20f, 6f) }
            "arrow" -> { line(5f, 12f, 19f, 12f); line(14f, 7f, 19f, 12f); line(14f, 17f, 19f, 12f) }
            "chevron" -> { line(9f, 6f, 15f, 12f); line(15f, 12f, 9f, 18f) }
            "close" -> { line(6f, 6f, 18f, 18f); line(18f, 6f, 6f, 18f) }
            else -> {
                drawCircle(color, 8f * unit, at(12f, 12f), style = stroke)
                line(12f, 6f, 12f, 12f); line(12f, 12f, 16f, 14f)
            }
        }
    }
}

@Composable
fun Label(text: String, modifier: Modifier = Modifier, color: Color = LocalCamColors.current.muted) =
    Text(text, modifier, color = color, style = COUITheme.textStyles.description)

@Composable
fun SectionTitle(title: String, summary: String? = null) {
    Text(title, style = COUITheme.textStyles.headlineXS, color = LocalCamColors.current.ink)
    if (summary != null) { Spacer(Modifier.height(4.dp)); Label(summary) }
}

@Composable
fun Panel(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    Card(
        modifier = modifier,
        cornerRadius = CardDefaults.CornerRadius,
        insideMargin = PaddingValues(16.dp),
        colors = CardDefaults.defaultColors(color = COUITheme.colorScheme.cardBackground),
        content = content,
    )
}

@Composable
fun camTextFieldColors(): TextFieldColors {
    val scheme = COUITheme.colorScheme
    return TextFieldDefaults.textFieldColors(
        labelColor = scheme.labelSecondary,
        borderColor = scheme.primary,
        unfocusedBorderColor = scheme.outline,
        disabledBorderColor = scheme.disabledTextFieldBorder,
        disabledTextColor = scheme.disabledNeutral,
    )
}

@Composable
fun Action(
    text: String,
    enabled: Boolean = true,
    primary: Boolean = false,
    compact: Boolean = false,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    val scheme = COUITheme.colorScheme
    val colors = if (primary) {
        ButtonDefaults.textButtonColorsPrimary(
            color = scheme.primary,
            disabledColor = scheme.secondaryButton,
            textColor = scheme.onPrimary,
            disabledTextColor = scheme.labelSecondary,
        )
    } else {
        ButtonDefaults.textButtonColors(
            disabledTextColor = scheme.labelSecondary.copy(alpha = 0.72f),
        )
    }
    TextButton(
        text = text,
        onClick = onClick,
        modifier = modifier,
        enabled = enabled,
        cornerRadius = if (compact) ButtonDefaults.CornerRadiusSmall else COUIRoundCorner.M,
        minWidth = if (compact) ButtonDefaults.MinWidthSmall else 76.dp,
        minHeight = if (compact) ButtonDefaults.MinHeightSmall else 40.dp,
        insideMargin = if (compact) ButtonDefaults.InsideMarginSmall
        else PaddingValues(horizontal = 16.dp, vertical = 9.dp),
        textStyle = if (compact) ButtonDefaults.textStyleSmall() else COUITheme.textStyles.buttonM,
        colors = colors,
    )
}

@Composable
fun Field(
    label: String,
    value: String,
    enabled: Boolean = true,
    modifier: Modifier = Modifier,
    placeholder: String = "",
    onValueChange: (String) -> Unit,
) {
    Column(modifier) {
        Label(label)
        Spacer(Modifier.height(6.dp))
        TextField(
            value = value,
            onValueChange = onValueChange,
            enabled = enabled,
            modifier = Modifier.fillMaxWidth().testTag("field:$label"),
            singleLine = true,
            label = placeholder,
            useLabelAsPlaceholder = true,
            backgroundMode = TextFieldMode.Rectangle,
            minHeight = 40.dp,
            insideMargin = DpSize(12.dp, 8.dp),
            cornerRadius = COUIRoundCorner.M,
            colors = camTextFieldColors(),
            textStyle = COUITheme.textStyles.bodyS.copy(color = COUITheme.colorScheme.labelPrimary),
        )
    }
}

@Composable
fun Choice(
    title: String,
    options: List<Pair<String, String>>,
    selected: String,
    enabled: Boolean = true,
    summary: String? = null,
    onSelect: (String) -> Unit,
) {
    val scheme = COUITheme.colorScheme
    val items = options.map { it.second }
    val selectedIndex = options.indexOfFirst { it.first == selected }.coerceAtLeast(0)
    val shape = SquircleShape(COUIRoundCorner.M)
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 40.dp, max = if (summary == null) 40.dp else Dp.Unspecified)
            .clip(shape)
            .background(scheme.container8, shape)
            .border(1.dp, scheme.divider, shape),
        contentAlignment = Alignment.Center,
    ) {
        WindowDropdownPreference(
            items = items,
            selectedIndex = selectedIndex,
            title = title,
            summary = summary,
            enabled = enabled && options.isNotEmpty(),
            insideMargin = PaddingValues(horizontal = 12.dp, vertical = 4.dp),
            onSelectedIndexChange = { idx ->
                options.getOrNull(idx)?.first?.let(onSelect)
            },
        )
    }
}

@Composable
fun ToggleRow(title: String, summary: String? = null, checked: Boolean, enabled: Boolean = true, onChange: (Boolean) -> Unit) {
    SwitchPreference(
        title = title,
        summary = summary,
        checked = checked,
        onCheckedChange = onChange,
        enabled = enabled,
        insideMargin = PaddingValues(horizontal = 4.dp, vertical = 10.dp),
    )
}

@Composable
fun CheckRow(text: String, state: ToggleableState, enabled: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val scheme = COUITheme.colorScheme
    val shape = SquircleShape(COUIRoundCorner.S)
    Row(
        modifier.fillMaxWidth()
            .clip(shape)
            .triStateToggleable(state, enabled = enabled, role = Role.Checkbox, onClick = onClick)
            .padding(horizontal = 6.dp, vertical = 5.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Checkbox(state, onClick = null, enabled = enabled)
        Spacer(Modifier.width(8.dp))
        Text(
            text = text,
            style = COUITheme.textStyles.bodyS,
            color = if (enabled) scheme.labelPrimary else scheme.disabledNeutral,
        )
    }
}

@Composable
fun RuleLine() {
    Spacer(Modifier.height(8.dp))
    HorizontalDivider(color = COUITheme.colorScheme.divider)
    Spacer(Modifier.height(8.dp))
}

@Composable
fun ScrollColumn(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    val scroll = rememberScrollState()
    Column(
        modifier = modifier.verticalScroll(scroll).padding(end = 4.dp, bottom = pageEdgeClearance),
        verticalArrangement = Arrangement.spacedBy(14.dp),
        content = content,
    )
}

@Composable
fun Badge(text: String, color: Color = LocalCamColors.current.accent) {
    val p = LocalCamColors.current
    val container = when (color) {
        p.success -> p.successContainer
        p.danger -> p.dangerContainer
        else -> p.selected
    }
    Box(
        modifier = Modifier
            .background(container, SquircleShape(COUIRoundCorner.S))
            .padding(horizontal = 8.dp, vertical = 4.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = text,
            style = COUITheme.textStyles.tag,
            color = color,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
fun EmptyContent(title: String, summary: String, icon: String = "card") {
    val scheme = COUITheme.colorScheme
    EmptyState(
        title = title,
        subtitle = summary,
        modifier = Modifier.fillMaxWidth().padding(vertical = 12.dp),
        sizeType = EmptyStateSizeType.Medium,
        illustrationWidth = 56.dp,
        illustrationHeight = 56.dp,
        colors = EmptyStateDefaults.emptyStateColors(),
        illustration = {
            Box(
                Modifier.size(56.dp).background(scheme.container8, SquircleShape(COUIRoundCorner.L)),
                contentAlignment = Alignment.Center,
            ) {
                CamIcon(icon, Modifier.size(28.dp))
            }
        },
    )
}

@Composable
fun PathText(text: String, modifier: Modifier = Modifier, maxLines: Int = 2) =
    Text(
        text = text,
        modifier = modifier,
        style = COUITheme.textStyles.description,
        color = COUITheme.colorScheme.labelSecondary,
        maxLines = maxLines,
        overflow = TextOverflow.Ellipsis,
    )
