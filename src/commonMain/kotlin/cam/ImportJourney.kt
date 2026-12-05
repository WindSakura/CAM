package cam

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.suqi8.coui.kmp.basic.Text

@Composable
fun ImportJourney(readiness: ImportReadiness) {
    val p = LocalCamColors.current
    Row(Modifier.fillMaxWidth().testTag("import-journey"), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        listOf("选择来源", "选择素材", "配置归档", "确认预览").forEachIndexed { index, label ->
            val active = index == readiness.stage
            val passed = index < readiness.stage
            Row(
                Modifier.weight(1f).background(if (active) p.selected else p.field, RoundedCornerShape(12.dp))
                    .padding(horizontal = 12.dp, vertical = 9.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (passed) CamIcon("check", Modifier.size(16.dp), p.accent)
                else Text("${index + 1}", color = if (active) p.accent else p.muted, fontSize = 12.sp)
                Text(label, color = if (active) p.ink else p.muted, fontSize = 12.sp, fontWeight = FontWeight.Medium)
            }
        }
    }
}
