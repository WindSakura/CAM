package cam

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import io.github.suqi8.coui.kmp.basic.Text
import io.github.suqi8.coui.kmp.theme.COUITheme

@Composable
fun ImportJourney(readiness: ImportReadiness) {
    val p = LocalCamColors.current
    val scheme = COUITheme.colorScheme
    Row(
        Modifier.fillMaxWidth().testTag("import-journey"),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        val labels = listOf("素材来源", "日期与拍摄批次", "导入配置", "目标路径预览")
        labels.forEachIndexed { index, label ->
            val active = index == readiness.stage
            val passed = index < readiness.stage
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                if (passed) {
                    CamIcon("check", Modifier.size(13.dp), p.accent)
                } else {
                    Text(
                        "${index + 1}",
                        style = COUITheme.textStyles.caption,
                        color = if (active) p.accent else p.muted,
                    )
                }
                Text(
                    label,
                    style = COUITheme.textStyles.caption,
                    color = if (active || passed) scheme.labelPrimary else p.muted,
                )
            }
            if (index < labels.lastIndex) {
                Box(Modifier.width(14.dp).height(1.dp).background(p.line))
            }
        }
    }
}
