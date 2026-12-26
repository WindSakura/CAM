package cam

import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.suqi8.coui.kmp.basic.FloatingToolbar
import io.github.suqi8.coui.kmp.basic.LinearProgressIndicator
import io.github.suqi8.coui.kmp.basic.Text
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
    val displayTitle: String = title,
)

fun transferDockState(
    state: EngineState,
    activity: TransferActivity?,
    ready: Boolean,
    settingsDirty: Boolean,
    closing: Boolean,
    readiness: ImportReadiness? = null,
    includeProgress: Boolean = true,
    selectionPending: Boolean = false,
    submitting: Boolean = false,
    backgroundOperation: String? = null,
    cancelPending: Boolean = false,
): TransferDockState {
    val operation = state.operation
    val backgroundPending = operation.isEmpty() && !backgroundOperation.isNullOrEmpty()
    val scanning = operation == "scan"
    val transferring = operation == "import"
    val backingUp = operation == "backup"
    val exportingReports = operation == "reports"
    val cancellable = scanning || transferring || backingUp || exportingReports
    val busy = operation.isNotEmpty() || backgroundPending
    val syncing = state.scanned && (operation == "plan" || settingsDirty || selectionPending)
    val scanActivity = activity?.takeIf { scanning && it.count > 0 }
    val report = state.report?.takeIf { !busy && !settingsDirty && !closing && !selectionPending && !submitting }
    var success = 0
    var skipped = 0
    var failed = 0
    var cancelled = 0
    if (report != null) {
        for (entry in report.entries) {
            when (entry.status) {
                "success" -> success++
                "skipped" -> skipped++
                "failed" -> failed++
                "cancelled" -> cancelled++
            }
        }
    }
    val retryable = failed > 0 || cancelled > 0
    val spaceInsufficient = readiness != null && !readiness.canImport &&
        readiness.title == DESTINATION_SPACE_INSUFFICIENT_TITLE
    val visibleReport = if (spaceInsufficient) null else report
    val reportSummary = when {
        report == null -> null
        report.status == "manifest_failed" -> "文件已校验，但导入清单未保存（成功 $success   跳过 $skipped）"
        else -> "成功 $success   跳过 $skipped   失败 $failed   取消 $cancelled"
    }
    val nextBatchSpaceSummary = readiness?.summary?.takeIf { it.isNotBlank() } ?: "目标磁盘空间不足"
    val canStart = ready && !busy && !settingsDirty && !closing && !selectionPending && !submitting &&
        state.plan != null && (readiness?.canImport ?: true)
    val cancelRequested = state.cancelRequested || cancelPending
    val finishing = transferring && activity?.message != null
    val count = state.selectedCount
    val title = when {
        closing -> "正在停止任务并保存设置"
        submitting -> "正在提交导入任务"
        cancelRequested && cancellable && !finishing -> "正在取消任务"
        scanning -> "正在扫描素材"
        operation == "devices" -> "正在读取存储卡或磁盘"
        backingUp -> "正在从主盘备份"
        exportingReports -> "正在导出报告"
        transferring -> activity?.label?.ifEmpty { null } ?: "正在准备导入"
        backgroundPending -> when (backgroundOperation) {
            "backup" -> "正在准备备份"
            "reports" -> "正在准备报告"
            else -> "正在准备后台任务"
        }
        syncing -> "正在更新目录预览"
        visibleReport != null -> statusLabel(visibleReport.status)
        !ready -> "正在连接本地引擎"
        readiness != null -> readiness.title
        state.scanned && count > 0 -> "准备就绪"
        state.scanned -> "请选择要导入的素材"
        else -> "等待选择存储卡、磁盘或文件夹"
    }
    val displayTitle = when {
        spaceInsufficient && report != null -> "${statusLabel(report.status)} · 下次整批空间不足"
        else -> title
    }
    val summary = when {
        closing -> "停止后清理未完成文件，来源素材保留"
        submitting -> "正在提交任务，请稍候"
        backgroundPending -> when (backgroundOperation) {
            "backup" -> "请选择备份目标文件夹或等待备份开始"
            "reports" -> "正在准备导出导入报告，请稍候"
            else -> "正在准备后台任务，请稍候"
        }
        finishing -> "正在保存导入记录"
        cancelRequested && cancellable -> if (scanning) "正在取消扫描任务" else "正在停止并清理未完成的文件"
        transferring -> activity?.current?.ifEmpty { null } ?: "正在准备文件与校验信息"
        backingUp -> activity?.current?.ifEmpty { null } ?: "正在从主盘备份素材，请稍候"
        exportingReports -> activity?.current?.ifEmpty { null } ?: "正在导出导入报告，请稍候"
        spaceInsufficient && report != null && reportSummary != null ->
            "本次导入${statusLabel(report.status)} · $reportSummary · 下次整批导入空间不足：$nextBatchSpaceSummary"
        spaceInsufficient -> nextBatchSpaceSummary
        reportSummary != null -> reportSummary
        scanActivity != null -> {
            val scanned = if (scanActivity.index > 0) {
                "已解析 ${scanActivity.index} / ${scanActivity.count} 个素材"
            } else {
                "已发现 ${scanActivity.count} 个素材"
            }
            if (scanActivity.current.isBlank()) scanned else "$scanned · ${scanActivity.current}"
        }
        scanning -> "扫描完成后可选择拍摄日期和批次"
        syncing -> when {
            settingsDirty || operation == "plan" -> readiness?.summary?.ifBlank { null } ?: "正在同步配置与预览"
            else -> "正在同步已选素材与预览"
        }
        readiness != null -> readiness.summary
        count > 0 -> "已选 $count 个文件 · ${bytes(state.selectedBytes)}"
        else -> "来源始终保留 · 同名文件不静默覆盖"
    }
    val live = activity.takeIf { includeProgress }
    val backgroundProgress = if (backingUp || exportingReports) live?.let(::transferProgress) else null
    return TransferDockState(
        title = title,
        summary = summary,
        displayTitle = displayTitle,
        action = when {
            cancellable && !finishing -> DockAction.Cancel
            report != null && retryable -> DockAction.Retry
            else -> DockAction.Import
        },
        actionLabel = when {
            cancellable && !finishing -> if (cancelRequested || closing) "正在取消" else "取消任务"
            report != null && retryable -> "重试未完成文件"
            visibleReport != null -> "再次导入"
            else -> "开始导入并校验"
        },
        actionEnabled = when {
            cancellable && !finishing -> !cancelRequested && !closing
            report != null && retryable -> ready && !settingsDirty && !closing && !selectionPending && !submitting
            else -> canStart
        },
        canOpenTarget = report?.root?.isNotEmpty() == true,
        tone = when {
            spaceInsufficient -> DockTone.Warning
            visibleReport?.status == "completed" -> DockTone.Success
            visibleReport != null -> DockTone.Warning
            else -> DockTone.Neutral
        },
        showProgress = cancellable,
        progress = when {
            transferring -> live?.progress?.toFloat()?.coerceIn(0f, 1f)
            backingUp || exportingReports -> backgroundProgress
            (scanActivity?.index ?: 0) > 0 -> live?.progress?.toFloat()?.coerceIn(0f, 1f)
            else -> null
        },
    )
}

private const val LARGE_FILE_BYTES = 64L * 1024 * 1024

internal fun importStats(live: TransferActivity, withFile: Boolean): String = buildString {
    val pct = (live.progress.coerceIn(0.0, 1.0) * 100).toInt()
    append("$pct% · ${bytes(live.doneBytes)} / ${bytes(live.totalBytes)} · ${bytes(live.speed)}/s · ${live.index} / ${live.count} 个文件")
    if (withFile) {
        if (live.fileTotal >= LARGE_FILE_BYTES) {
            append(" · 当前文件 ${bytes(live.fileBytes)} / ${bytes(live.fileTotal)}")
        }
        val name = live.current.substringAfterLast('/').substringAfterLast('\\')
        if (name.isNotEmpty()) append(" · $name")
    }
}

private fun transferProgress(activity: TransferActivity): Float? {
    val fraction = when {
        activity.totalBytes > 0L -> activity.doneBytes.toDouble() / activity.totalBytes
        activity.fileTotal > 0L -> activity.fileBytes.toDouble() / activity.fileTotal
        activity.count > 0 -> activity.index.toDouble() / activity.count
        activity.progress > 0.0 -> activity.progress
        else -> return null
    }
    return fraction.toFloat().coerceIn(0f, 1f)
}

@Composable
fun TransferDock(c: CamController) {
    val headerActivity by remember(c) {
        derivedStateOf {
            c.activity?.let { TransferActivity(kind = it.kind, label = it.label, current = it.current,
                index = if (it.kind == "scan") it.index else 0, count = if (it.kind == "scan") it.count else 0,
                message = it.message) }
        }
    }
    val state = transferDockState(
        c.state,
        headerActivity,
        c.ready,
        c.settingsDirty,
        c.closing,
        c.readiness,
        includeProgress = false,
        selectionPending = c.selectionPending,
        submitting = c.submitting,
        backgroundOperation = c.backgroundOperation,
        cancelPending = c.cancelRequested,
    )
    val onAction: (DockAction) -> Unit = remember(c) {
        { action ->
            when (action) {
                DockAction.Import -> c.importFiles()
                DockAction.Cancel -> c.cancel()
                DockAction.Retry -> c.retry()
                DockAction.OpenTarget -> c.report?.root?.let(c::openDirectory)
            }
        }
    }
    val enabled = when (state.action) {
        DockAction.Import -> c.canStart
        DockAction.Retry -> c.canRetry
        else -> state.actionEnabled
    }
    if (c.page != 0) {
        if (c.operation.isNotEmpty() || !c.backgroundOperation.isNullOrEmpty() || c.submitting || c.closing || c.report != null) {
            CompactTransferDock(state, c.reduceMotion, onReturnImport = { c.navigate(0) }) { CompactDockProgress(c) }
        }
    } else {
        ImportHeaderDock(c, state, enabled, onAction)
    }
}

@Composable
private fun ImportHeaderDock(c: CamController, state: TransferDockState, enabled: Boolean, onAction: (DockAction) -> Unit) {
    val operation = c.operation
    val preparing = operation.isEmpty() && !c.backgroundOperation.isNullOrEmpty()
    val busy = operation.isNotEmpty() || preparing
    val syncing = c.submitting || (c.state.scanned && (c.settingsDirty || c.selectionPending || operation == "plan"))
    val visibleReport = c.report != null && !busy && !c.settingsDirty && !c.selectionPending && !c.submitting && !c.closing
    val visibleStatus = c.closing || syncing || busy
    Box(
        Modifier.fillMaxWidth().heightIn(min = 40.dp).testTag("transfer-dock"),
        contentAlignment = Alignment.CenterEnd,
    ) {
        when {
            visibleStatus -> ImportStatusHeader(c, state, enabled, onAction)
            visibleReport -> ImportResultHeader(c, state, onAction)
            c.canStart -> ImportReadyHeader(c, state, onAction)
            else -> ImportReasonHeader(state)
        }
    }
}

@Composable
private fun ImportStatusHeader(c: CamController, state: TransferDockState, enabled: Boolean, onAction: (DockAction) -> Unit) {
    val scheme = COUITheme.colorScheme
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f), horizontalAlignment = Alignment.End) {
            Text(
                state.displayTitle,
                modifier = Modifier.fillMaxWidth(),
                style = COUITheme.textStyles.bodyM,
                color = scheme.labelPrimary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                textAlign = TextAlign.End,
            )
            DockDetail(c, state)
        }
        if (state.action == DockAction.Cancel) {
            Spacer(Modifier.width(12.dp))
            Action(state.actionLabel, enabled = enabled, onClick = { onAction(DockAction.Cancel) })
        }
    }
}

@Composable
private fun DockDetail(c: CamController, state: TransferDockState) {
    val live = c.activity?.takeIf { c.transferring && !c.closing && !c.cancelRequested && it.kind == "import" && it.message == null }
    Text(
        if (live != null) importStats(live, withFile = true) else state.summary,
        modifier = Modifier.fillMaxWidth(),
        style = COUITheme.textStyles.description,
        color = LocalCamColors.current.muted,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        textAlign = TextAlign.End,
    )
    if (state.showProgress) {
        Spacer(Modifier.height(6.dp))
        DockProgressBar(c)
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ImportResultHeader(c: CamController, state: TransferDockState, onAction: (DockAction) -> Unit) {
    val p = LocalCamColors.current
    val scheme = COUITheme.colorScheme
    val titleColor = when (state.tone) {
        DockTone.Success -> p.success
        DockTone.Warning -> p.danger
        DockTone.Neutral -> scheme.labelPrimary
    }
    val spaceInsufficient = !c.readiness.canImport && c.readiness.title == DESTINATION_SPACE_INSUFFICIENT_TITLE
    val retry = state.action == DockAction.Retry
    val showRetry = retry && c.canRetry
    val showReimport = !retry && c.canStart
    val reason = if (!showRetry && !showReimport && !spaceInsufficient) c.readiness.title.takeIf { it.isNotBlank() } else null
    val detail = reason ?: state.summary
    val hasButtons = state.canOpenTarget || showRetry || showReimport
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f), horizontalAlignment = Alignment.End) {
            Text(
                state.displayTitle,
                modifier = Modifier.fillMaxWidth(),
                style = COUITheme.textStyles.bodyM,
                color = titleColor,
                textAlign = TextAlign.End,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (detail.isNotBlank()) {
                Text(
                    detail,
                    modifier = Modifier.fillMaxWidth(),
                    style = COUITheme.textStyles.description,
                    color = p.muted,
                    textAlign = TextAlign.End,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        if (hasButtons) {
            Spacer(Modifier.width(12.dp))
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (state.canOpenTarget) Action("打开目标目录") { onAction(DockAction.OpenTarget) }
                if (showRetry) Action(state.actionLabel, primary = true, enabled = c.canRetry) { onAction(DockAction.Retry) }
                if (showReimport) Action(state.actionLabel, primary = true, enabled = c.canStart) { onAction(DockAction.Import) }
            }
        }
    }
}

@Composable
private fun ImportReadyHeader(c: CamController, state: TransferDockState, onAction: (DockAction) -> Unit) {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End, verticalAlignment = Alignment.CenterVertically) {
        Text(
            text = "已选 ${c.state.selectedCount} 个 · ${bytes(c.state.selectedBytes)}",
            modifier = Modifier.weight(1f, fill = false),
            style = COUITheme.textStyles.bodyS,
            color = LocalCamColors.current.muted,
            textAlign = TextAlign.End,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Spacer(Modifier.width(12.dp))
        Action(state.actionLabel, primary = true, enabled = c.canStart) { onAction(DockAction.Import) }
    }
}

@Composable
private fun ImportReasonHeader(state: TransferDockState) {
    val p = LocalCamColors.current
    val scheme = COUITheme.colorScheme
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.End,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f, fill = false), horizontalAlignment = Alignment.End) {
            Text(
                state.title,
                style = COUITheme.textStyles.bodyS,
                color = if (state.tone == DockTone.Warning) p.danger else scheme.labelPrimary,
                textAlign = TextAlign.End,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (state.summary.isNotBlank()) {
                Text(
                    state.summary,
                    style = COUITheme.textStyles.description,
                    color = p.muted,
                    textAlign = TextAlign.End,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        Spacer(Modifier.width(12.dp))
        Action(state.actionLabel, primary = true, enabled = false) {}
    }
}

private fun dockIcon(state: TransferDockState): String = when {
    state.tone == DockTone.Success -> "check"
    state.tone == DockTone.Warning -> "file"
    state.showProgress -> "clock"
    else -> "card"
}

@Composable
private fun CompactTransferDock(
    state: TransferDockState,
    reduceMotion: Boolean,
    onReturnImport: () -> Unit,
    progress: @Composable () -> Unit,
) {
    val p = LocalCamColors.current
    val scheme = COUITheme.colorScheme
    val (statusColor, statusBg) = when (state.tone) {
        DockTone.Success -> p.success to p.successContainer
        DockTone.Warning -> p.danger to p.dangerContainer
        DockTone.Neutral -> p.accent to p.selected
    }
    val dockShape = camShapeExtraLarge
    val widthModifier = if (state.showProgress) Modifier.widthIn(min = 420.dp, max = 480.dp) else Modifier
    FloatingToolbar(
        modifier = widthModifier
            .border(1.dp, scheme.divider, dockShape)
            .testTag("transfer-dock"),
        materialEffect = false,
        color = scheme.cardBackground,
        cornerRadius = COUIRoundCorner.XL,
        shadowElevation = if (p.dark) 0.dp else 3.dp,
        showDivider = false,
        outSidePadding = PaddingValues(0.dp),
    ) {
        Column(
            Modifier.animateContentSize(tween(if (reduceMotion) 0 else 200))
                .padding(horizontal = 16.dp, vertical = 8.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Box(
                    Modifier.size(28.dp).background(statusBg, camShapeMedium),
                    contentAlignment = Alignment.Center,
                ) {
                    CamIcon(dockIcon(state), Modifier.size(18.dp), statusColor)
                }
                Spacer(Modifier.width(10.dp))
                Text(
                    text = state.displayTitle,
                    modifier = Modifier.weight(1f, fill = false),
                    style = COUITheme.textStyles.bodyS,
                    color = scheme.labelPrimary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Spacer(Modifier.width(12.dp))
                Action("返回素材导入", compact = true, onClick = onReturnImport)
            }
            if (state.showProgress) progress()
        }
    }
}



@Composable
private fun DockProgressBar(c: CamController) {
    val live = c.activity
    val importing = c.transferring
    val background = c.operation == "backup" || c.operation == "reports"
    val progress = when {
        importing -> live?.progress?.toFloat()?.coerceIn(0f, 1f)
        background -> live?.let(::transferProgress)
        else -> live?.takeIf { it.index > 0 }?.progress?.toFloat()?.coerceIn(0f, 1f)
    }
    LinearProgressIndicator(
        progress = progress,
        modifier = Modifier.fillMaxWidth().testTag("dock-progress"),
        height = 4.dp,
    )
}

@Composable
private fun CompactDockProgress(c: CamController) {
    val live = c.activity?.takeIf { c.transferring && !c.closing && !c.cancelRequested && it.kind == "import" && it.message == null }
    Column(Modifier.fillMaxWidth().padding(top = 8.dp)) {
        DockProgressBar(c)
        if (live != null) {
            Spacer(Modifier.height(4.dp))
            Text(
                importStats(live, withFile = false),
                modifier = Modifier.fillMaxWidth(),
                style = COUITheme.textStyles.description,
                color = LocalCamColors.current.muted,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

