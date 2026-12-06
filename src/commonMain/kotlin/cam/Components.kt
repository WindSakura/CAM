package cam

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.suqi8.coui.kmp.basic.*
import io.github.suqi8.coui.kmp.preference.CheckboxPreference
import io.github.suqi8.coui.kmp.preference.SwitchPreference
import io.github.suqi8.coui.kmp.preference.WindowDropdownPreference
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
    Text(text, modifier, color = color, fontSize = 12.sp, lineHeight = 18.sp)

@Composable
fun SectionTitle(title: String, summary: String? = null) {
    Text(title, fontSize = 17.sp, lineHeight = 26.sp, fontWeight = FontWeight.SemiBold, color = LocalCamColors.current.ink)
    if (summary != null) { Spacer(Modifier.height(4.dp)); Label(summary) }
}

@Composable
fun Panel(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    Card(
        modifier = modifier,
        cornerRadius = 22.dp,
        insideMargin = PaddingValues(22.dp),
        colors = CardDefaults.defaultColors(color = LocalCamColors.current.panel),
        content = content,
    )
}

@Composable
fun Action(text: String, enabled: Boolean = true, primary: Boolean = false, modifier: Modifier = Modifier, onClick: () -> Unit) {
    TextButton(
        text = text,
        onClick = onClick,
        modifier = modifier,
        enabled = enabled,
        cornerRadius = 12.dp,
        minHeight = 40.dp,
        insideMargin = PaddingValues(horizontal = 18.dp, vertical = 10.dp),
        colors = if (primary) ButtonDefaults.textButtonColorsPrimary() else ButtonDefaults.textButtonColors(),
    )
}

@Composable
fun Field(label: String, value: String, enabled: Boolean = true, modifier: Modifier = Modifier, onValueChange: (String) -> Unit) {
    val p = LocalCamColors.current
    Column(modifier) {
        Label(label)
        Spacer(Modifier.height(7.dp))
        TextField(
            value = value,
            onValueChange = onValueChange,
            enabled = enabled,
            modifier = Modifier.fillMaxWidth().testTag("field:$label"),
            singleLine = true,
            backgroundMode = TextFieldMode.Rectangle,
            insideMargin = DpSize(13.dp, 11.dp),
            cornerRadius = 12.dp,
            textStyle = COUITheme.textStyles.bodyM.copy(fontSize = 13.sp, color = p.ink),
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
    val p = LocalCamColors.current
    val items = options.map { it.second }
    val selectedIndex = options.indexOfFirst { it.first == selected }.coerceAtLeast(0)
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .background(p.field, RoundedCornerShape(14.dp)),
    ) {
        WindowDropdownPreference(
            items = items,
            selectedIndex = selectedIndex,
            title = title,
            summary = summary,
            enabled = enabled && options.isNotEmpty(),
            insideMargin = PaddingValues(horizontal = 14.dp, vertical = 10.dp),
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
fun CheckRow(text: String, state: ToggleableState, enabled: Boolean = true, onClick: () -> Unit) {
    CheckboxPreference(
        title = text,
        checked = state == ToggleableState.On,
        onCheckedChange = { onClick() },
        enabled = enabled,
        insideMargin = PaddingValues(horizontal = 4.dp, vertical = 6.dp),
    )
}

@Composable
fun RuleLine() {
    Spacer(Modifier.height(8.dp))
    HorizontalDivider(color = LocalCamColors.current.line)
    Spacer(Modifier.height(8.dp))
}

@Composable
fun ScrollColumn(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    val scroll = rememberScrollState()
    Column(
        modifier = modifier.verticalScroll(scroll).padding(end = 4.dp, bottom = pageEdgeClearance),
        verticalArrangement = Arrangement.spacedBy(18.dp),
        content = content,
    )
}

@Composable
fun Badge(text: String, color: Color = LocalCamColors.current.accent) {
    Text(
        text,
        color = color,
        fontSize = 11.sp,
        modifier = Modifier.background(color.copy(alpha = 0.14f), RoundedCornerShape(8.dp)).padding(horizontal = 9.dp, vertical = 4.dp),
    )
}

@Composable
fun EmptyContent(title: String, summary: String, icon: String = "card") {
    val p = LocalCamColors.current
    Column(Modifier.fillMaxWidth().padding(vertical = 16.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Box(Modifier.size(52.dp).background(p.field, RoundedCornerShape(18.dp)), contentAlignment = Alignment.Center) {
            CamIcon(icon, Modifier.size(26.dp))
        }
        Spacer(Modifier.height(14.dp))
        Text(title, fontSize = 15.sp, fontWeight = FontWeight.Medium, color = p.ink)
        Spacer(Modifier.height(8.dp))
        Label(summary, Modifier.widthIn(max = 340.dp))
    }
}

@Composable
fun PathText(text: String, modifier: Modifier = Modifier, maxLines: Int = 2) =
    Text(text, modifier, fontSize = 12.sp, color = LocalCamColors.current.muted, maxLines = maxLines, overflow = TextOverflow.Ellipsis)
