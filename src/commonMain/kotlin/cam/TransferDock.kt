package cam

import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.suqi8.coui.kmp.basic.FloatingToolbar
import io.github.suqi8.coui.kmp.basic.LinearProgressIndicator
import io.github.suqi8.coui.kmp.basic.Text
import io.github.suqi8.coui.kmp.squircle.SquircleShape
import io.github.suqi8.coui.kmp.theme.COUIRoundCorner
import io.github.suqi8.coui.kmp.theme.COUITheme

enum class DockAction { Import, Cancel, Retry, OpenTarget }
enum class DockTone { Neutral, Success, Warning }

@Immutable
data class TransferDockState(
    val title: String,
    val summary: String,
    val action: DockAction = DockAction.Import,
    val actionLabel: String = "开始导入并校验",
    val actionEnabled: Boolean = false,
    val canOpenTarget: Boolean = false,
    val tone: DockTone = DockTone.Neutral,
    val showProgress: Boolean = false,
    val progress: Float? = null,
    val fileProgress: Float? = null,
    val fileDetail: String? = null,
    val totalDetail: String? = null,
    val speed: String? = null,
)

fun transferDockState(
    state: EngineState,
    activity: TransferActivity?,
    ready: Boolean,
    settingsDirty: Boolean,
    closing: Boolean,
    readiness: ImportReadiness? = null,
): TransferDockState {
    val operation = state.operation
    val busy = operation.isNotEmpty()
    val scanning = operation == "scan"
    val transferring = operation == "import"
    val scanActivity = activity?.takeIf { scanning && it.count > 0 }
    val report = state.report?.takeIf { !busy && !settingsDirty && !closing }
    val records = report?.entries.orEmpty()
    val retryable = records.any { it.status == "failed" || it.status == "cancelled" }
    val canStart = ready && !busy && !settingsDirty && !closing && state.plan != null && (readiness?.canImport ?: true)
    val cancelRequested = state.cancelRequested
    val count = state.selectedCount
    val title = when {
        closing -> "正在停止任务并保存设置"
        scanning -> "正在扫描素材"
        operation == "plan" || settingsDirty -> "正在更新目录预览"
        operation == "devices" -> "正在读取存储设备"
        transferring -> if (cancelRequested) "正在取消任务" else activity?.label?.ifEmpty { null } ?: "正在准备导入"
        report != null -> statusLabel(report.status)
        !ready -> "正在连接本地引擎"
        readiness != null -> readiness.title
        state.scanned && count > 0 -> "准备就绪"
        state.scanned -> "请选择要导入的素材"
        else -> "等待选择素材来源"
    }
    val summary = when {
        closing -> "停止后清理未完成文件，来源素材保留"
        transferring -> activity?.current?.ifEmpty { null } ?: "正在准备文件与校验信息"
        report != null -> "成功 ${records.count { it.status == "success" }}   " +
            "跳过 ${records.count { it.status == "skipped" }}   " +
            "失败 ${records.count { it.status == "failed" }}   " +
            "取消 ${records.count { it.status == "cancelled" }}"
        scanActivity != null -> {
            val scanned = if (scanActivity.index > 0) {
                "已解析 ${scanActivity.index} / ${scanActivity.count} 个素材"
            } else {
                "已发现 ${scanActivity.count} 个素材"
            }
            if (scanActivity.current.isBlank()) scanned else "$scanned · ${scanActivity.current}"
        }
        scanning -> "扫描完成后可选择拍摄日期和批次"
        readiness != null -> readiness.summary
        count > 0 -> "已选 $count 个文件 · ${bytes(state.selectedBytes)}"
        else -> "来源始终保留 · 同名文件不静默覆盖"
    }
    val cancellable = scanning || transferring
    val fileTotal = activity?.fileTotal ?: 0L
    val fileBytes = activity?.fileBytes ?: 0L
    return TransferDockState(
        title = title,
        summary = summary,
        action = when {
            cancellable -> DockAction.Cancel
            report != null && retryable -> DockAction.Retry
            else -> DockAction.Import
        },
        actionLabel = when {
            cancellable -> if (cancelRequested || closing) "正在取消" else "取消任务"
            report != null && retryable -> "重试未完成文件"
            report != null -> "再次导入"
            else -> "开始导入并校验"
        },
        actionEnabled = when {
            cancellable -> !cancelRequested && !closing
            report != null && retryable -> ready && !settingsDirty && !closing
            else -> canStart
        },
        canOpenTarget = report?.root?.isNotEmpty() == true,
        tone = when {
            report?.status == "completed" -> DockTone.Success
            report != null -> DockTone.Warning
            else -> DockTone.Neutral
        },
        showProgress = busy,
        progress = activity?.takeIf { transferring || (scanActivity?.index ?: 0) > 0 }
            ?.progress?.toFloat()?.coerceIn(0f, 1f),
        fileProgress = if (transferring && fileTotal > 0L) (fileBytes.toDouble() / fileTotal).toFloat().coerceIn(0f, 1f) else null,
        fileDetail = if (transferring && activity != null) "当前文件 ${bytes(fileBytes)} / ${bytes(fileTotal)}" else null,
        totalDetail = if (transferring && activity != null) "总体 ${bytes(activity.doneBytes)} / ${bytes(activity.totalBytes)}" else null,
        speed = if (transferring && activity != null) "${bytes(activity.speed)}/s  ·  ${activity.index} / ${activity.count} 个文件" else null,
    )
}

@Composable
fun TransferDock(c: CamController) {
    TransferDock(
        state = transferDockState(c.state, c.activity, c.ready, c.settingsDirty, c.closing, c.readiness),
        reduceMotion = c.reduceMotion,
    ) { action ->
        when (action) {
            DockAction.Import -> c.importFiles()
            DockAction.Cancel -> c.cancel()
            DockAction.Retry -> c.retry()
            DockAction.OpenTarget -> c.report?.root?.let(c::openDirectory)
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun TransferDock(state: TransferDockState, reduceMotion: Boolean, onAction: (DockAction) -> Unit) {
    val p = LocalCamColors.current
    val scheme = COUITheme.colorScheme
    val (statusColor, statusBg) = when (state.tone) {
        DockTone.Success -> scheme.success to scheme.containerGreen
        DockTone.Warning -> scheme.error to scheme.containerRed
        DockTone.Neutral -> scheme.primary to scheme.containerTheme
    }
    val dockRadius = COUIRoundCorner.XL
    val dockShape = SquircleShape(dockRadius)
    FloatingToolbar(
        modifier = Modifier.fillMaxWidth()
            .border(1.dp, scheme.outline, dockShape)
            .testTag("transfer-dock"),
        materialEffect = false,
        color = scheme.cardBackground,
        cornerRadius = dockRadius,
        shadowElevation = if (p.dark) 0.dp else 3.dp,
        showDivider = false,
        outSidePadding = PaddingValues(0.dp),
    ) {
        Column(
            Modifier.fillMaxWidth().animateContentSize(tween(if (reduceMotion) 0 else 200))
                .padding(horizontal = 16.dp, vertical = 10.dp),
        ) {
            BoxWithConstraints(Modifier.fillMaxWidth()) {
                val narrow = maxWidth < 720.dp
                Column {
                    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                        Box(
                            Modifier.size(36.dp).background(statusBg, SquircleShape(COUIRoundCorner.M)),
                            contentAlignment = Alignment.Center,
                        ) {
                            CamIcon(if (state.tone == DockTone.Success) "check" else "clock", color = statusColor)
                        }
                        Spacer(Modifier.width(12.dp))
                        Column(Modifier.weight(1f)) {
                            Text(
                                state.title,
                                style = COUITheme.textStyles.bodyM,
                                color = scheme.labelPrimary,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            PathText(state.summary, maxLines = 1)
                        }
                        if (!narrow) {
                            Spacer(Modifier.width(20.dp))
                            DockActions(state, onAction)
                        }
                    }
                    if (narrow) {
                        Spacer(Modifier.height(10.dp))
                        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) { DockActions(state, onAction) }
                    }
                }
            }
            if (state.showProgress) {
                Column(Modifier.fillMaxWidth().testTag("dock-progress").padding(top = 12.dp)) {
                    LinearProgressIndicator(progress = state.progress, modifier = Modifier.fillMaxWidth(), height = 5.dp)
                    if (state.totalDetail != null) {
                        Spacer(Modifier.height(6.dp))
                        FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(18.dp)) {
                            Label("${state.totalDetail}  ·  ${((state.progress ?: 0f) * 100).toInt()}%")
                            state.speed?.let { Label(it) }
                        }
                    }
                    if (state.fileDetail != null) {
                        Spacer(Modifier.height(8.dp))
                        LinearProgressIndicator(progress = state.fileProgress, modifier = Modifier.fillMaxWidth(), height = 3.dp)
                        Spacer(Modifier.height(5.dp))
                        Label(state.fileDetail)
                    }
                }
            }
        }
    }
}

@Composable
private fun DockActions(state: TransferDockState, onAction: (DockAction) -> Unit) {
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        if (state.canOpenTarget) Action("打开目标目录") { onAction(DockAction.OpenTarget) }
        Action(state.actionLabel, enabled = state.actionEnabled, primary = state.action != DockAction.Cancel) {
            onAction(state.action)
        }
    }
}
