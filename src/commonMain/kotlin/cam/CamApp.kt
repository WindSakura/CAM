package cam

import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.key.*
import androidx.compose.ui.unit.dp
import io.github.suqi8.coui.kmp.basic.Text
import io.github.suqi8.coui.kmp.basic.TopTips
import io.github.suqi8.coui.kmp.basic.TopTipsDefaults
import io.github.suqi8.coui.kmp.theme.COUITheme
import io.github.suqi8.coui.kmp.window.WindowDialog
import kotlinx.coroutines.delay

@Composable
fun CamAppRoot(bridge: PlatformBridge) {
    val scope = rememberCoroutineScope()
    val controller = remember(bridge) { CamController(scope, bridge) }
    val themeMode by remember(controller) { derivedStateOf { controller.settings.themeMode } }
    LaunchedEffect(controller) { controller.start() }

    CamTheme(themeMode) {
        val colors = LocalCamColors.current
        LaunchedEffect(colors.dark) { controller.syncWindowTheme(colors.dark) }
        CamApp(controller)
        val saveError = controller.closeSaveError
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
        if (saveError != null) {
            WindowDialog(
                show = true,
                title = "无法保存设置",
                summary = saveError,
                onDismissRequest = controller::dismissClose,
            ) {
                Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Action("重试保存并退出", primary = true, modifier = Modifier.fillMaxWidth()) { controller.closeApp() }
                    Action("放弃未保存设置并退出", modifier = Modifier.fillMaxWidth()) { controller.closeApp(discardSettings = true) }
                    Action("返回", modifier = Modifier.fillMaxWidth(), onClick = controller::dismissClose)
                }
            }
        }
    }
}

@Composable
fun CamApp(controller: CamController) {
    val p = LocalCamColors.current
    LaunchedEffect(controller.notice) {
        val current = controller.notice ?: return@LaunchedEffect
        delay(if (current.length > 120) 9000 else 5000)
        if (controller.notice == current) controller.notice = null
    }
    Column(
        Modifier.fillMaxSize().background(p.canvas)
            .padding(start = 24.dp, end = 24.dp, top = 18.dp)
            .onPreviewKeyEvent {
                val modifierPressed = if (controller.isMacOs) it.isMetaPressed else it.isCtrlPressed
                if (it.type != KeyEventType.KeyDown || !modifierPressed || !controller.canUseImportShortcuts) {
                    false
                } else when {
                    it.key == Key.O -> {
                        controller.chooseDirectory(controller::scan)
                        true
                    }
                    it.key == Key.Enter && controller.canStart -> {
                        controller.importFiles()
                        true
                    }
                    else -> false
                }
            },
    ) {
        val currentPage = CamPage.entries[controller.page]
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(currentPage.title, style = COUITheme.textStyles.headlineM, color = p.ink)
                Spacer(Modifier.height(2.dp))
                Label(currentPage.summary)
            }
            Spacer(Modifier.width(16.dp))
            Box(
                Modifier.widthIn(max = 1200.dp).fillMaxWidth(0.68f),
                contentAlignment = Alignment.CenterEnd,
            ) { TransferDock(controller) }
        }
        Column(Modifier.weight(1f).fillMaxWidth()) {
            Spacer(Modifier.height(14.dp))
            controller.error?.let { error ->
                val scheme = COUITheme.colorScheme
                TopTips(
                    text = error,
                    modifier = Modifier.fillMaxWidth(),
                    onClose = { controller.clearError() },
                    colors = TopTipsDefaults.topTipsColors(
                        containerColor = p.dangerContainer,
                        contentColor = scheme.labelPrimary,
                        closeButtonColor = scheme.container8,
                        closeIconColor = scheme.labelSecondary,
                    ),
                )
                Spacer(Modifier.height(12.dp))
            }
            controller.notice?.let { notice ->
                val scheme = COUITheme.colorScheme
                TopTips(
                    text = notice,
                    modifier = Modifier.fillMaxWidth(),
                    onClose = { controller.notice = null },
                    colors = TopTipsDefaults.topTipsColors(
                        containerColor = p.selected,
                        contentColor = scheme.labelPrimary,
                        closeButtonColor = scheme.container8,
                        closeIconColor = scheme.labelSecondary,
                    ),
                )
                Spacer(Modifier.height(12.dp))
            }
            BottomEdgeFade(Modifier.weight(1f).fillMaxWidth()) {
                Crossfade(
                    targetState = currentPage,
                    modifier = Modifier.fillMaxSize(),
                    animationSpec = tween(if (controller.reduceMotion) 0 else 150),
                    label = "page",
                ) { page ->
                    when (page) {
                        CamPage.Import -> Workspace(controller)
                        CamPage.Structure -> StructurePage(controller)
                        CamPage.History -> HistoryPage(controller)
                        CamPage.Settings -> SettingsPage(controller)
                    }
                }
            }
        }
        Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
            BottomNavigation(controller.page, controller.reduceMotion, controller::navigate)
        }
    }
}
