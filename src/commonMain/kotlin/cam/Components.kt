package cam

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.triStateToggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.takeOrElse
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathBuilder
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import io.github.suqi8.coui.kmp.basic.*
import io.github.suqi8.coui.kmp.preference.PreferenceCategory
import io.github.suqi8.coui.kmp.preference.SwitchPreference
import io.github.suqi8.coui.kmp.preference.WindowDropdownPreference
import io.github.suqi8.coui.kmp.popup.WindowDropdownPopup
import io.github.suqi8.coui.kmp.squircle.SquircleShape
import io.github.suqi8.coui.kmp.theme.COUIRoundCorner
import io.github.suqi8.coui.kmp.theme.COUITheme
import kotlin.math.roundToInt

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

private fun navigationIcon(name: String, build: ImageVector.Builder.() -> Unit): ImageVector =
    ImageVector.Builder(
        name = name,
        defaultWidth = 24.dp,
        defaultHeight = 24.dp,
        viewportWidth = 24f,
        viewportHeight = 24f,
    ).apply(build).build()

private fun ImageVector.Builder.navStroke(block: PathBuilder.() -> Unit) {
    path(
        fill = null,
        stroke = SolidColor(Color.Black),
        strokeLineWidth = 1.8f,
        strokeLineCap = StrokeCap.Round,
        strokeLineJoin = StrokeJoin.Round,
        pathBuilder = block,
    )
}

private fun ImageVector.Builder.navFill(block: PathBuilder.() -> Unit) {
    path(
        fill = SolidColor(Color.Black),
        stroke = null,
        pathBuilder = block,
    )
}

internal val CamNavImportIcon: ImageVector by lazy {
    navigationIcon("CamNavImport") {
        navStroke {
            moveTo(7f, 3f); lineTo(17f, 3f)
            quadTo(19f, 3f, 19f, 5f); lineTo(19f, 19f)
            quadTo(19f, 21f, 17f, 21f); lineTo(7f, 21f)
            quadTo(5f, 21f, 5f, 19f); lineTo(5f, 5f)
            quadTo(5f, 3f, 7f, 3f); close()
            moveTo(9f, 6f); lineTo(9f, 10f)
            moveTo(12f, 6f); lineTo(12f, 10f)
            moveTo(15f, 6f); lineTo(15f, 10f)
            moveTo(9f, 16f); lineTo(15f, 16f)
        }
    }
}

internal val CamNavStructureIcon: ImageVector by lazy {
    navigationIcon("CamNavStructure") {
        navStroke {
            moveTo(3f, 7f); lineTo(3f, 19f)
            lineTo(21f, 19f); lineTo(21f, 7f)
            lineTo(12f, 7f); lineTo(10f, 4f)
            lineTo(3f, 4f); close()
        }
    }
}

internal val CamNavHistoryIcon: ImageVector by lazy {
    navigationIcon("CamNavHistory") {
        navStroke {
            moveTo(7f, 3f); lineTo(17f, 3f)
            quadTo(19f, 3f, 19f, 5f); lineTo(19f, 19f)
            quadTo(19f, 21f, 17f, 21f); lineTo(7f, 21f)
            quadTo(5f, 21f, 5f, 19f); lineTo(5f, 5f)
            quadTo(5f, 3f, 7f, 3f); close()
            moveTo(8f, 8f); lineTo(16f, 8f)
            moveTo(8f, 12f); lineTo(16f, 12f)
            moveTo(8f, 16f); lineTo(13f, 16f)
        }
    }
}

internal val CamNavSettingsIcon: ImageVector by lazy {
    navigationIcon("CamNavSettings") {
        navStroke {
            moveTo(4f, 6f); lineTo(20f, 6f)
            moveTo(4f, 12f); lineTo(20f, 12f)
            moveTo(4f, 18f); lineTo(20f, 18f)
        }
        navFill {
            circle(9f, 6f, 2.4f)
            circle(16f, 12f, 2.4f)
            circle(11f, 18f, 2.4f)
        }
    }
}

private fun PathBuilder.circle(cx: Float, cy: Float, radius: Float) {
    val k = radius * 0.5523f
    moveTo(cx, cy - radius)
    curveTo(cx + k, cy - radius, cx + radius, cy - k, cx + radius, cy)
    curveTo(cx + radius, cy + k, cx + k, cy + radius, cx, cy + radius)
    curveTo(cx - k, cy + radius, cx - radius, cy + k, cx - radius, cy)
    curveTo(cx - radius, cy - k, cx - k, cy - radius, cx, cy - radius)
    close()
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
fun StepTitle(number: Int, title: String, stage: Int, summary: String? = null) {
    val p = LocalCamColors.current
    val scheme = COUITheme.colorScheme
    val done = number - 1 < stage
    val active = number - 1 == stage
    Row(verticalAlignment = Alignment.CenterVertically) {
        Box(
            Modifier.size(22.dp).background(
                if (done) p.selected else if (active) p.accent else scheme.container8,
                CircleShape,
            ),
            contentAlignment = Alignment.Center,
        ) {
            if (done) {
                CamIcon("check", Modifier.size(13.dp), p.accent)
            } else {
                Text(
                    number.toString(),
                    style = COUITheme.textStyles.caption,
                    color = if (active) p.onAccent else p.muted,
                )
            }
        }
        Spacer(Modifier.width(8.dp))
        Text(title, style = COUITheme.textStyles.headlineXS, color = p.ink)
    }
    if (summary != null) {
        Spacer(Modifier.height(4.dp))
        Label(summary, Modifier.padding(start = 30.dp))
    }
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

private val camFieldLineInset = 12.dp

@Composable
private fun Modifier.camFieldSurface(shape: Shape, focused: Boolean): Modifier {
    val p = LocalCamColors.current
    val lineColor = if (focused) p.accent else p.fieldLine
    val lineHeight = if (focused) 2.dp else 1.dp
    return this
        .clip(shape)
        .background(p.field, shape)
        .drawWithContent {
            drawContent()
            val inset = camFieldLineInset.toPx().roundToInt()
            val left = inset.coerceAtMost((size.width / 2f).toInt().coerceAtLeast(0))
            val right = (size.width.toInt() - inset).coerceAtLeast(left + 1)
            val bottom = size.height.toInt().coerceAtLeast(1)
            val thickness = lineHeight.toPx().roundToInt().coerceAtLeast(1)
            val top = (bottom - thickness).coerceAtLeast(0)
            drawRect(
                color = lineColor,
                topLeft = Offset(left.toFloat(), top.toFloat()),
                size = Size((right - left).toFloat(), (bottom - top).toFloat()),
            )
        }
}

@Composable
fun camTextFieldColors(): TextFieldColors {
    val p = LocalCamColors.current
    return TextFieldDefaults.textFieldColors(
        labelColor = p.fieldLabel,
        borderColor = Color.Transparent,
        unfocusedBorderColor = Color.Transparent,
        disabledBorderColor = Color.Transparent,
        disabledTextColor = p.fieldLabel,
    )
}

@Composable
internal fun CamTextField(
    value: String,
    onValueChange: (String) -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    label: String = "",
    showClearButton: Boolean = false,
    minHeight: Dp = 40.dp,
    insideMargin: DpSize = DpSize(12.dp, 8.dp),
) {
    val p = LocalCamColors.current
    val scheme = COUITheme.colorScheme
    val interaction = remember { MutableInteractionSource() }
    val focused by interaction.collectIsFocusedAsState()
    val shape = SquircleShape(COUIRoundCorner.M)
    TextField(
        value = value,
        onValueChange = onValueChange,
        enabled = enabled,
        modifier = modifier.camFieldSurface(shape, focused && enabled),
        singleLine = true,
        label = label,
        useLabelAsPlaceholder = true,
        backgroundMode = TextFieldMode.Rectangle,
        minHeight = minHeight,
        insideMargin = insideMargin,
        cornerRadius = COUIRoundCorner.M,
        colors = camTextFieldColors(),
        textStyle = COUITheme.textStyles.bodyS.copy(color = scheme.labelPrimary),
        showClearButton = showClearButton,
        interactionSource = interaction,
        cursorBrush = SolidColor(p.accent),
    )
}

@Composable
internal fun camChipColors(selected: Boolean): ChipColors = ChipDefaults.chipColors(
    countColor = if (selected) COUITheme.colorScheme.onPrimary else LocalCamColors.current.muted,
)

@Composable
internal fun camCheckboxColors(): CheckboxColors {
    val scheme = COUITheme.colorScheme
    val p = LocalCamColors.current
    return CheckboxDefaults.checkboxColors(
        checkedForegroundColor = scheme.onPrimary,
        disabledCheckedForegroundColor = p.muted,
        checkedBackgroundColor = scheme.primary,
        uncheckedBackgroundColor = p.muted,
        disabledCheckedBackgroundColor = scheme.primary.copy(alpha = 0.30f),
        disabledUncheckedBackgroundColor = scheme.disabledTextFieldBorder,
    )
}

@Composable
fun Action(
    text: String,
    enabled: Boolean = true,
    primary: Boolean = false,
    compact: Boolean = false,
    containerColor: Color = Color.Unspecified,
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
            color = containerColor.takeOrElse { scheme.secondaryButton },
            disabledTextColor = scheme.labelSecondary,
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
        Label(label, color = LocalCamColors.current.fieldLabel)
        Spacer(Modifier.height(6.dp))
        CamTextField(
            value = value,
            onValueChange = onValueChange,
            enabled = enabled,
            modifier = Modifier.fillMaxWidth().testTag("field:$label"),
            label = placeholder,
        )
    }
}

internal val camShapeExtraSmall = SquircleShape(COUIRoundCorner.XS)
internal val camShapeSmall = SquircleShape(COUIRoundCorner.S)
internal val camShapeMedium = SquircleShape(COUIRoundCorner.M)
internal val camShapeLarge = SquircleShape(COUIRoundCorner.L)
internal val camShapeExtraLarge = SquircleShape(COUIRoundCorner.XL)

@Composable
fun Choice(
    title: String,
    options: List<Pair<String, String>>,
    selected: String,
    enabled: Boolean = true,
    summary: String? = null,
    onSelect: (String) -> Unit,
) {
    val selectedIndex = options.indexOfFirst { it.first == selected }.coerceAtLeast(0)
    WindowDropdownPreference(
        items = options.map { it.second },
        selectedIndex = selectedIndex,
        title = title,
        summary = summary,
        enabled = enabled && options.isNotEmpty(),
        onSelectedIndexChange = { index -> options.getOrNull(index)?.let { onSelect(it.first) } },
    )
}

@Composable
internal fun CamDropdown(
    options: List<Pair<String, String>>,
    selected: String,
    enabled: Boolean = true,
    modifier: Modifier = Modifier,
    onSelect: (String) -> Unit,
) {
    val scheme = COUITheme.colorScheme
    val p = LocalCamColors.current
    val shape = camShapeMedium
    val selectedIndex = options.indexOfFirst { it.first == selected }.coerceAtLeast(0)
    val selectedText = options.getOrNull(selectedIndex)?.second.orEmpty()
    val interactive = enabled && options.isNotEmpty()
    var expanded by remember { mutableStateOf(false) }
    val interaction = remember { MutableInteractionSource() }
    val focused by interaction.collectIsFocusedAsState()
    val preciseClickState = rememberPreciseClickState()
    val entry = remember(options, selectedIndex, onSelect) {
        DropdownEntry(
            options.mapIndexed { index, option ->
                DropdownItem(
                    text = option.second,
                    selected = index == selectedIndex,
                    onClick = { onSelect(option.first) },
                )
            },
        )
    }
    Box(
        modifier = modifier
            .heightIn(min = 40.dp, max = 40.dp)
            .camFieldSurface(shape, interactive && focused),
        contentAlignment = Alignment.Center,
    ) {
        BasicComponent(
            modifier = Modifier.fillMaxWidth().preciseClickAnchor(preciseClickState),
            interactionSource = interaction,
            title = null,
            endActions = {
                Text(
                    text = selectedText,
                    modifier = Modifier.weight(1f, fill = false),
                    style = COUITheme.textStyles.bodyS,
                    color = if (interactive) scheme.labelPrimary else p.fieldLabel,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    textAlign = TextAlign.End,
                )
                Spacer(Modifier.width(4.dp))
                DropdownArrowEndAction(actionColor = p.fieldLabel)
                WindowDropdownPopup(
                    entry = entry,
                    show = expanded,
                    onDismiss = { expanded = false },
                    onDismissFinished = { preciseClickState.clear() },
                    maxHeight = null,
                    dropdownColors = DropdownDefaults.dropdownColors(),
                    collapseOnSelection = true,
                    preciseClickState = preciseClickState,
                )
            },
            insideMargin = PaddingValues(horizontal = 12.dp, vertical = 0.dp),
            onClick = { if (interactive) expanded = !expanded },
            role = Role.DropdownList,
            enabled = interactive,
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
    )
}

@Composable
fun CamCategory(title: String, endWidget: (@Composable RowScope.() -> Unit)? = null) = PreferenceCategory(
    title = title,
    insideMargin = PaddingValues(start = 16.dp, end = if (endWidget != null) 8.dp else 16.dp),
    endWidget = endWidget,
)

@Composable
fun CheckRow(text: String, state: ToggleableState, enabled: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val scheme = COUITheme.colorScheme
    val shape = camShapeSmall
    Row(
        modifier.fillMaxWidth()
            .clip(shape)
            .triStateToggleable(state, enabled = enabled, role = Role.Checkbox, onClick = onClick)
            .padding(horizontal = 6.dp, vertical = 5.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Checkbox(state, onClick = null, enabled = enabled, colors = camCheckboxColors())
        Spacer(Modifier.width(8.dp))
        Text(
            text = text,
            style = COUITheme.textStyles.bodyS,
            color = if (enabled) scheme.labelPrimary else LocalCamColors.current.muted,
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
            .background(container, camShapeSmall)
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
                Modifier.size(56.dp).background(scheme.container8, camShapeLarge),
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
        color = LocalCamColors.current.muted,
        maxLines = maxLines,
        overflow = TextOverflow.Ellipsis,
    )
