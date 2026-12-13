package cam

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import io.github.suqi8.coui.kmp.basic.Text
import io.github.suqi8.coui.kmp.squircle.SquircleShape
import io.github.suqi8.coui.kmp.theme.COUIRoundCorner
import io.github.suqi8.coui.kmp.theme.COUITheme

@Composable
fun ImportJourney(readiness: ImportReadiness) {
    val p = LocalCamColors.current
    val scheme = COUITheme.colorScheme
    val shape = SquircleShape(COUIRoundCorner.M)
    Row(Modifier.fillMaxWidth().testTag("import-journey"), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        listOf("选择来源", "选择素材", "配置归档", "确认预览").forEachIndexed { index, label ->
            val active = index == readiness.stage
            val passed = index < readiness.stage
            val container = when {
                active -> p.selected
                passed -> scheme.container8
                else -> scheme.container4
            }
            Row(
                Modifier.weight(1f).background(container, shape)
                    .padding(horizontal = 12.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (passed) CamIcon("check", Modifier.size(15.dp), scheme.primary)
                else Text(
                    "${index + 1}",
                    style = COUITheme.textStyles.caption,
                    color = if (active) scheme.primary else scheme.labelSecondary,
                )
                Text(
                    label,
                    style = COUITheme.textStyles.caption,
                    color = if (active || passed) scheme.labelPrimary else scheme.labelSecondary,
                )
            }
        }
    }
}
