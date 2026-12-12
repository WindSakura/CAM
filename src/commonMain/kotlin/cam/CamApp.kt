package cam

import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.key.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.suqi8.coui.kmp.basic.Text
import io.github.suqi8.coui.kmp.window.WindowDialog

@Composable
fun CamAppRoot(bridge: PlatformBridge) {
    val scope = rememberCoroutineScope()
    val controller = remember { CamController(scope, bridge) }
    LaunchedEffect(Unit) { controller.start() }

    CamTheme(controller.settings.themeMode) {
        val colors = LocalCamColors.current
        LaunchedEffect(colors.dark) { controller.syncWindowTheme(colors.dark) }
        CamApp(controller)
        WindowDialog(
            show = controller.confirmClose,
            title = "停止任务并退出？",
            summary = "CAM 会先取消当前任务并清理未完成文件。来源素材保留。",
            onDismissRequest = { controller.confirmClose = false },
        ) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Action("继续任务", modifier = Modifier.weight(1f)) { controller.confirmClose = false }
                Action("停止并退出", primary = true, modifier = Modifier.weight(1f)) { controller.closeApp() }
            }
        }
    }
}

@Composable
fun CamApp(controller: CamController) {
    val p = LocalCamColors.current
    Row(
        Modifier.fillMaxSize().background(p.canvas).onPreviewKeyEvent {
            val modifierPressed = if (controller.isMacOs) it.isMetaPressed else it.isCtrlPressed
            if (it.type == KeyEventType.KeyDown && modifierPressed) {
                when (it.key) {
                    Key.O -> { if (!controller.busy) controller.chooseDirectory(controller::scan); true }
                    Key.Enter -> { controller.importFiles(); true }
                    else -> false
                }
            } else false
        },
    ) {
        CamSidebar(controller.page, controller.reduceMotion) { controller.page = it }
        Column(Modifier.weight(1f).fillMaxHeight().padding(start = 24.dp, end = 24.dp, top = 18.dp, bottom = 14.dp)) {
            val titles = listOf("素材导入", "存储结构", "传输记录", "软件设置")
            val summaries = listOf(
                "从存储卡到素材库，每一份文件都经过校验。",
                "让每次拍摄都有清晰、可追溯的位置。",
                "查看文件级结果、校验记录与导入清单。",
                "按你的设备和工作方式配置 CAM。",
            )
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(titles[controller.page], fontSize = 24.sp, lineHeight = 32.sp, fontWeight = FontWeight.Bold, color = p.ink)
                    Spacer(Modifier.height(2.dp))
                    Label(summaries[controller.page])
                }
                if (controller.page == 0) Action(
                    "选择素材来源",
                    enabled = controller.ready && !controller.busy && !controller.closing,
                    primary = true,
                ) { controller.chooseDirectory(controller::scan) }
            }
            Spacer(Modifier.height(14.dp))
            controller.error?.let { error ->
                val bannerShape = RoundedCornerShape(12.dp)
                Row(
                    Modifier.fillMaxWidth()
                        .background(p.danger.copy(alpha = if (p.dark) 0.16f else 0.09f), bannerShape)
                        .border(1.dp, p.danger.copy(alpha = if (p.dark) 0.36f else 0.25f), bannerShape)
                        .padding(horizontal = 14.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(error, Modifier.weight(1f), fontSize = 12.sp, color = if (p.dark) p.ink else p.danger, maxLines = 3)
                    Spacer(Modifier.width(10.dp))
                    Action("关闭", compact = true) { controller.clearError() }
                }
                Spacer(Modifier.height(12.dp))
            }
            BottomEdgeBlur(Modifier.weight(1f).fillMaxWidth()) {
                Crossfade(
                    targetState = controller.page,
                    modifier = Modifier.fillMaxSize(),
                    animationSpec = tween(if (controller.reduceMotion) 0 else 150),
                    label = "page",
                ) { page ->
                    when (page) {
                        0 -> Workspace(controller)
                        1 -> StructurePage(controller)
                        2 -> HistoryPage(controller)
                        3 -> SettingsPage(controller)
                    }
                }
            }
            Spacer(Modifier.height(10.dp))
            Box(Modifier.fillMaxWidth()) { TransferDock(controller) }
        }
    }
}
