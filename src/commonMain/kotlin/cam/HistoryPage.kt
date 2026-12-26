package cam

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.unit.dp
import io.github.suqi8.coui.kmp.basic.Chip
import io.github.suqi8.coui.kmp.basic.Text
import io.github.suqi8.coui.kmp.theme.COUITheme
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive

private enum class HistoryView { SessionLogs, Detail }

private data class SessionLogState(val lines: List<String>, val liveTail: Boolean)

@Composable
fun HistoryPage(c: CamController) {
    val history = c.state.history
    val logs = c.state.logs
    val sortedHistory = remember(history) { sortHistoryByStarted(history) }
    val unfinishedHistory = remember(sortedHistory) { sortedHistory.filter(::hasUnfinishedRecord) }
    var selectedId by remember { mutableStateOf<String?>(null) }
    var onlyUnfinished by remember { mutableStateOf(false) }
    var showUnfinishedEntries by remember { mutableStateOf(false) }
    val visibleHistory = if (onlyUnfinished) unfinishedHistory else sortedHistory
    val selected = remember(visibleHistory, selectedId) {
        selectedId?.let { id -> visibleHistory.firstOrNull { it.id == id } } ?: visibleHistory.firstOrNull()
    }

    LaunchedEffect(visibleHistory, selectedId) {
        if (selectedId != null && visibleHistory.none { it.id == selectedId }) {
            selectedId = null
            showUnfinishedEntries = false
        }
    }

    var viewChoice by remember { mutableStateOf<HistoryView?>(null) }
    val view = viewChoice ?: if (selected != null) HistoryView.Detail else HistoryView.SessionLogs

    val liveMessage = c.activity?.message.orEmpty()
    val session = remember(logs, liveMessage) {
        val liveShown = liveMessage.isNotBlank() && logs.lastOrNull()?.contains(liveMessage) != true
        SessionLogState(if (liveShown) logs + liveMessage else logs, liveShown)
    }

    var attempt by remember(selected?.id) { mutableIntStateOf(0) }
    var detail by remember(selected?.id, selected?.manifestPath, selected?.manifestSaved, attempt) {
        mutableStateOf<ImportReport?>(null)
    }
    var failure by remember(selected?.id, selected?.manifestPath, selected?.manifestSaved, attempt) {
        mutableStateOf<String?>(null)
    }
    LaunchedEffect(selected?.id, selected?.manifestPath, selected?.manifestSaved, attempt) {
        val id = selected?.id ?: return@LaunchedEffect
        try {
            val loaded = c.historyDetail(id)
            currentCoroutineContext().ensureActive()
            detail = loaded
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (error: Exception) {
            currentCoroutineContext().ensureActive()
            failure = error.message ?: "无法读取导入清单"
        }
    }

    val unfinishedEntries = remember(detail) { detail?.entries?.filter(::isUnfinishedEntry).orEmpty() }
    val unfinishedCount = if (detail != null) {
        unfinishedEntries.size
    } else {
        (selected?.failedCount ?: 0) + (selected?.cancelledCount ?: 0)
    }
    val filteringUnfinished = showUnfinishedEntries && unfinishedCount > 0
    val shownEntries = if (filteringUnfinished) unfinishedEntries else detail?.entries.orEmpty()
    val displayedReport = remember(detail, filteringUnfinished, unfinishedEntries) {
        detail?.let { current -> if (filteringUnfinished) current.copy(entries = unfinishedEntries) else current }
    }
    val logsCopyable = session.lines.isNotEmpty()
    val detailCopyable = detail != null && failure == null && shownEntries.isNotEmpty()
    val copyable = when (view) {
        HistoryView.SessionLogs -> logsCopyable
        HistoryView.Detail -> detailCopyable
    }
    val onCopy: () -> Unit = {
        when (view) {
            HistoryView.SessionLogs -> if (session.lines.isNotEmpty()) c.copyLogs(session.lines, null)
            HistoryView.Detail -> {
                val report = displayedReport
                if (detailCopyable && report != null) c.copyLogs(emptyList(), report)
            }
        }
    }
    val onExport: () -> Unit = {
        when (view) {
            HistoryView.SessionLogs -> if (session.lines.isNotEmpty()) c.exportLogs(session.lines, null)
            HistoryView.Detail -> {
                val report = displayedReport
                if (detailCopyable && report != null) c.exportLogs(emptyList(), report)
            }
        }
    }
    val saving = selected?.id?.let { it in c.savingManifestIds } == true
    val saveError = selected?.id?.let { c.manifestSaveErrors[it] }

    val logContent: @Composable (Modifier) -> Unit = { modifier ->
        LogPanel(
            c = c,
            view = view,
            onViewChange = { viewChoice = it },
            session = session,
            selected = selected,
            detail = detail,
            failure = failure,
            shownEntries = shownEntries,
            unfinishedCount = unfinishedCount,
            filteringUnfinished = filteringUnfinished,
            saving = saving,
            saveError = saveError,
            copyable = copyable,
            onCopy = onCopy,
            onExport = onExport,
            onToggleUnfinished = { showUnfinishedEntries = !filteringUnfinished },
            onRetryDetail = { attempt++ },
            modifier = modifier,
        )
    }
    val historyContent: @Composable (Modifier) -> Unit = { modifier ->
        HistoryPanel(
            c = c,
            visibleHistory = visibleHistory,
            totalCount = history.size,
            unfinishedCount = unfinishedHistory.size,
            selectedId = selected?.id,
            onlyUnfinished = onlyUnfinished,
            onOnlyUnfinishedChange = { onlyUnfinished = it },
            onSelect = { item, unfinished ->
                selectedId = item.id
                showUnfinishedEntries = unfinished
                viewChoice = HistoryView.Detail
            },
            modifier = modifier,
        )
    }

    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.TopStart) {
        BoxWithConstraints(Modifier.fillMaxSize()) {
            if (maxWidth >= 900.dp) {
                Row(Modifier.fillMaxSize(), horizontalArrangement = Arrangement.spacedBy(18.dp)) {
                    logContent(Modifier.weight(1f).fillMaxHeight())
                    historyContent(Modifier.width(330.dp).fillMaxHeight())
                }
            } else {
                ScrollColumn(Modifier.fillMaxSize()) {
                    logContent(Modifier.fillMaxWidth().height(330.dp))
                    historyContent(Modifier.fillMaxWidth().height(300.dp))
                }
            }
        }
    }
}

private fun isUnfinishedEntry(entry: ReportEntry): Boolean =
    entry.status == "failed" || entry.status == "cancelled"

private fun hasUnfinishedRecord(item: ImportSummary): Boolean =
    item.status != "completed" || item.failedCount > 0 || item.cancelledCount > 0

private data class StartedKey(val seconds: Long, val nanos: Int) : Comparable<StartedKey> {
    override fun compareTo(other: StartedKey): Int =
        if (seconds != other.seconds) seconds.compareTo(other.seconds) else nanos.compareTo(other.nanos)
}

private fun sortHistoryByStarted(history: List<ImportSummary>): List<ImportSummary> {
    if (history.size < 2) return history
    val oldest = StartedKey(Long.MIN_VALUE, Int.MIN_VALUE)
    return history.withIndex().sortedWith(
        compareByDescending<IndexedValue<ImportSummary>> { startedKey(it.value.started) ?: oldest }
            .thenBy { it.index },
    ).map { it.value }
}

private fun startedKey(raw: String): StartedKey? {
    val text = raw.trim()
    if (text.length < 19) return null
    if (text[4] != '-' || text[7] != '-' || text[13] != ':' || text[16] != ':') return null
    if (text[10] != 'T' && text[10] != 't' && text[10] != ' ') return null
    val year = parseDigits(text, 0, 4) ?: return null
    val month = parseDigits(text, 5, 2) ?: return null
    val day = parseDigits(text, 8, 2) ?: return null
    val hour = parseDigits(text, 11, 2) ?: return null
    val minute = parseDigits(text, 14, 2) ?: return null
    val second = parseDigits(text, 17, 2) ?: return null
    if (month !in 1..12 || day !in 1..31 || hour !in 0..23 || minute !in 0..59 || second !in 0..60) return null
    var position = 19
    var nanos = 0
    if (position < text.length && (text[position] == '.' || text[position] == ',')) {
        position++
        var scale = 100_000_000
        var fractionDigits = 0
        while (position < text.length && text[position] in '0'..'9') {
            if (fractionDigits < 9) {
                nanos += (text[position].code - '0'.code) * scale
                scale /= 10
            }
            fractionDigits++
            position++
        }
        if (fractionDigits == 0) return null
    }
    var offsetSeconds = 0L
    if (position < text.length) {
        when (text[position]) {
            'Z', 'z' -> {
                position++
                if (position != text.length) return null
            }
            '+', '-' -> {
                val sign = if (text[position] == '+') 1L else -1L
                position++
                val offsetHour = parseDigits(text, position, 2) ?: return null
                position += 2
                if (position < text.length && text[position] == ':') position++
                val offsetMinute = parseDigits(text, position, 2) ?: return null
                position += 2
                if (position != text.length || offsetHour !in 0..23 || offsetMinute !in 0..59) return null
                offsetSeconds = sign * (offsetHour * 3600L + offsetMinute * 60L)
            }
            else -> return null
        }
    }
    val days = daysFromCivil(year, month, day)
    val seconds = days * 86_400L + hour * 3600L + minute * 60L + second - offsetSeconds
    return StartedKey(seconds, nanos)
}

private fun parseDigits(text: String, start: Int, count: Int): Int? {
    if (start < 0 || start + count > text.length) return null
    var value = 0
    for (index in start until start + count) {
        val ch = text[index]
        if (ch !in '0'..'9') return null
        value = value * 10 + (ch.code - '0'.code)
    }
    return value
}

private fun daysFromCivil(year: Int, month: Int, day: Int): Long {
    val adjustedYear = year - if (month <= 2) 1 else 0
    val era = (if (adjustedYear >= 0) adjustedYear else adjustedYear - 399) / 400
    val yearOfEra = adjustedYear - era * 400
    val shiftedMonth = (month + 9) % 12
    val dayOfYear = (153 * shiftedMonth + 2) / 5 + day - 1
    val dayOfEra = yearOfEra * 365 + yearOfEra / 4 - yearOfEra / 100 + dayOfYear
    return era.toLong() * 146_097L + dayOfEra.toLong() - 719_468L
}

@Composable
private fun LogPanel(
    c: CamController,
    view: HistoryView,
    onViewChange: (HistoryView) -> Unit,
    session: SessionLogState,
    selected: ImportSummary?,
    detail: ImportReport?,
    failure: String?,
    shownEntries: List<ReportEntry>,
    unfinishedCount: Int,
    filteringUnfinished: Boolean,
    saving: Boolean,
    saveError: String?,
    copyable: Boolean,
    onCopy: () -> Unit,
    onExport: () -> Unit,
    onToggleUnfinished: () -> Unit,
    onRetryDetail: () -> Unit,
    modifier: Modifier,
) {
    val list = rememberLazyListState()
    val danger = LocalCamColors.current.danger
    val operation = c.operation
    val cancellableOperation = operation == "backup" || operation == "reports"
    val cancelRequested = c.state.cancelRequested
    val archiveReady = c.ready && !c.busy && !c.submitting && !c.closing && detail != null && failure == null
    LaunchedEffect(view, selected?.id, filteringUnfinished) { list.scrollToItem(0) }
    Panel(modifier) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Row(
                Modifier.weight(1f),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Chip(
                    selected = view == HistoryView.SessionLogs,
                    onClick = { onViewChange(HistoryView.SessionLogs) },
                    label = "本次会话日志",
                    count = session.lines.size.toString(),
                    colors = camChipColors(view == HistoryView.SessionLogs),
                )
                Chip(
                    selected = view == HistoryView.Detail,
                    onClick = { onViewChange(HistoryView.Detail) },
                    label = "历史明细",
                    colors = camChipColors(view == HistoryView.Detail),
                )
            }
            Action("复制日志", enabled = copyable, compact = true, onClick = onCopy)
            Spacer(Modifier.width(8.dp))
            Action("导出日志", enabled = copyable, compact = true, onClick = onExport)
            if (cancellableOperation) {
                Spacer(Modifier.width(8.dp))
                Action(
                    when {
                        operation == "backup" -> if (cancelRequested) "正在取消备份…" else "取消备份"
                        else -> if (cancelRequested) "正在取消导出…" else "取消导出"
                    },
                    enabled = c.ready && !cancelRequested && !c.closing,
                    compact = true,
                    onClick = { c.cancel() },
                )
            }
        }
        Spacer(Modifier.height(8.dp))
        if (view == HistoryView.SessionLogs) {
            Label("本次运行日志，与历史明细分开复制和导出。")
            Spacer(Modifier.height(12.dp))
            LazyColumn(
                state = list,
                modifier = Modifier.weight(1f).fillMaxWidth(),
                contentPadding = PaddingValues(bottom = pageEdgeClearance),
            ) {
                if (session.lines.isEmpty()) {
                    item(key = "empty-session-log", contentType = "status") {
                        Box(Modifier.fillParentMaxSize(), contentAlignment = Alignment.Center) {
                            EmptyContent("暂无会话日志", "完成扫描或开始导入后，运行日志会显示在这里。", icon = "log")
                        }
                    }
                }
                items(session.lines.size, key = { "session:$it:${session.lines[it]}" }, contentType = { "log" }) { index ->
                    val line = session.lines[index]
                    if (session.liveTail && index == session.lines.lastIndex) {
                        Label(line)
                    } else {
                        Text(
                            line,
                            style = COUITheme.textStyles.bodyXS,
                            color = COUITheme.colorScheme.labelPrimary,
                            modifier = Modifier.padding(vertical = 5.dp),
                        )
                    }
                }
            }
        } else {
            if (selected != null) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        statusLabel(selected.status),
                        style = COUITheme.textStyles.bodyM,
                        color = LocalCamColors.current.ink,
                    )
                    Spacer(Modifier.width(8.dp))
                    Label(selected.started.replace('T', ' ').take(19))
                }
            }
            LazyColumn(
                state = list,
                modifier = Modifier.weight(1f).fillMaxWidth(),
                contentPadding = PaddingValues(bottom = pageEdgeClearance),
            ) {
                if (selected == null) {
                    item(key = "detail-none", contentType = "status") {
                        Box(Modifier.fillParentMaxSize(), contentAlignment = Alignment.Center) {
                            EmptyContent("暂无导入明细", "完成导入后在这里查看每个文件的校验结果。", icon = "file")
                        }
                    }
                } else {
                    item(key = "detail-path:${selected.id}", contentType = "status") {
                        Column {
                            Spacer(Modifier.height(10.dp))
                            PathText(selected.root, maxLines = 2)
                            if (selected.manifestPath.isNotBlank()) PathText("清单：${selected.manifestPath}", maxLines = 2)
                        }
                    }
                    if (!selected.manifestSaved) {
                        item(key = "detail-manifest:${selected.id}", contentType = "status") {
                            Column {
                                Spacer(Modifier.height(8.dp))
                                Label("导入清单尚未保存到磁盘，可在此重试保存。", color = danger)
                                saveError?.let { Label(it, color = danger) }
                                Spacer(Modifier.height(6.dp))
                                Action(if (saving) "正在保存…" else "重试保存清单", compact = true, enabled = !saving) {
                                    c.saveManifest(selected.id)
                                }
                            }
                        }
                    }
                    item(key = "detail-actions:${selected.id}", contentType = "status") {
                        val archivable = selected.status == "completed" && selected.manifestSaved
                        Column {
                            Spacer(Modifier.height(8.dp))
                            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                Action(
                                    "打开目标目录",
                                    compact = true,
                                    enabled = selected.root.isNotBlank(),
                                ) { c.openDirectory(selected.root) }
                                if (archivable) {
                                    Action("从主盘备份…", enabled = archiveReady, compact = true) { c.backup(selected.id) }
                                    Action("导出报告", enabled = archiveReady, compact = true) { c.exportReports(selected.id) }
                                }
                                if (unfinishedCount > 0) {
                                    Action(
                                        if (filteringUnfinished) "显示全部文件" else "查看未完成文件（$unfinishedCount）",
                                        compact = true,
                                        onClick = onToggleUnfinished,
                                    )
                                }
                            }
                            if (archivable) {
                                Spacer(Modifier.height(6.dp))
                                Label("备份从主盘重读并写入独立目录；报告在主盘生成 PDF、TXT、SHA-256、MHL 1.1 并重新校验。")
                            }
                            Spacer(Modifier.height(12.dp))
                        }
                    }
                    item(key = "detail-header", contentType = "status") {
                        val header = if (filteringUnfinished) {
                            "未完成文件（${shownEntries.size}）"
                        } else {
                            "文件级结果（${shownEntries.size}）"
                        }
                        Text(
                            header,
                            style = COUITheme.textStyles.bodyS,
                            color = COUITheme.colorScheme.labelPrimary,
                            modifier = Modifier.padding(bottom = 4.dp),
                        )
                    }
                    when {
                        failure != null -> item(key = "detail-error", contentType = "status") {
                            Column {
                                Label(failure, color = danger)
                                Spacer(Modifier.height(6.dp))
                                Action("重试加载", compact = true, onClick = onRetryDetail)
                            }
                        }
                        detail == null -> item(key = "detail-loading", contentType = "status") {
                            Label("正在读取导入清单…")
                        }
                        shownEntries.isEmpty() -> item(key = "detail-empty", contentType = "status") {
                            Label(if (filteringUnfinished) "没有未完成文件" else "清单没有文件记录")
                        }
                        else -> itemsIndexed(
                            shownEntries,
                            key = { index, entry -> "detail:$index:${entry.source}" },
                            contentType = { _, _ -> "result" },
                        ) { _, entry -> FileResult(entry) }
                    }
                }
            }
        }
    }
}

@Composable
private fun FileResult(entry: ReportEntry) {
    val p = LocalCamColors.current
    Column(Modifier.fillMaxWidth().padding(vertical = 12.dp)) {
        Badge(statusLabel(entry.status), if (entry.status == "success" || entry.status == "skipped") p.success else p.danger)
        Spacer(Modifier.height(6.dp))
        PathText(entry.source)
        PathText("目标：${entry.destination}")
        if (entry.sha256.isNotEmpty()) Label("SHA-256  ${entry.sha256}")
        if (entry.error.isNotEmpty()) Label(entry.error, color = p.danger)
    }
}

@Composable
private fun HistoryPanel(
    c: CamController,
    visibleHistory: List<ImportSummary>,
    totalCount: Int,
    unfinishedCount: Int,
    selectedId: String?,
    onlyUnfinished: Boolean,
    onOnlyUnfinishedChange: (Boolean) -> Unit,
    onSelect: (ImportSummary, Boolean) -> Unit,
    modifier: Modifier,
) {
    val list = rememberLazyListState()
    LaunchedEffect(onlyUnfinished) {
        if (visibleHistory.isNotEmpty()) list.scrollToItem(0)
    }
    Panel(modifier) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) { SectionTitle("导入记录", "最近 100 次任务") }
            Action("打开清单目录", enabled = c.ready, compact = true) { c.openManifestsDirectory() }
        }
        Spacer(Modifier.height(8.dp))
        CheckRow(
            "仅看未完成（$unfinishedCount）",
            if (onlyUnfinished) ToggleableState.On else ToggleableState.Off,
            enabled = true,
            modifier = Modifier.fillMaxWidth(),
        ) { onOnlyUnfinishedChange(!onlyUnfinished) }
        Spacer(Modifier.height(4.dp))
        LazyColumn(
            state = list,
            modifier = Modifier.weight(1f).fillMaxWidth(),
            contentPadding = PaddingValues(bottom = pageEdgeClearance),
        ) {
            if (visibleHistory.isEmpty()) item(key = "empty-history", contentType = "status") {
                Box(Modifier.fillParentMaxSize(), contentAlignment = Alignment.Center) {
                    if (totalCount == 0) {
                        EmptyContent("暂无导入记录", "完成一次导入后，这里会保留最近 100 次任务记录。", icon = "log")
                    } else {
                        EmptyContent("没有未完成的导入记录", "取消“仅看未完成”筛选即可查看全部记录。", icon = "check")
                    }
                }
            }
            items(visibleHistory, key = { it.id }, contentType = { "history" }) { item ->
                HistoryCard(item, item.id == selectedId) { unfinished -> onSelect(item, unfinished) }
            }
        }
    }
}

private enum class StatusTone { Done, Problem, Neutral }

@Composable
private fun HistoryCard(item: ImportSummary, selected: Boolean, onSelect: (Boolean) -> Unit) {
    val p = LocalCamColors.current
    val scheme = COUITheme.colorScheme
    val shape = camShapeMedium
    val tone = when (item.status) {
        "completed" -> StatusTone.Done
        "manifest_failed", "partial", "cancelled" -> StatusTone.Problem
        else -> StatusTone.Neutral
    }
    val statusColor = when (tone) {
        StatusTone.Done -> p.success
        StatusTone.Problem -> p.danger
        StatusTone.Neutral -> p.muted
    }
    val statusIcon = when (tone) {
        StatusTone.Done -> "check"
        StatusTone.Problem -> if (item.status == "manifest_failed") "file" else "close"
        StatusTone.Neutral -> "clock"
    }
    Column(
        Modifier.fillMaxWidth().padding(vertical = 5.dp)
            .clip(shape)
            .background(if (selected) p.selected else scheme.container8, shape)
            .border(1.dp, if (selected) p.accent else Color.Transparent, shape)
            .clickable { onSelect(false) }
            .padding(14.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            CamIcon(statusIcon, Modifier.size(16.dp), statusColor)
            Text(statusLabel(item.status), style = COUITheme.textStyles.bodyM, color = statusColor)
            if (!item.manifestSaved) Badge("未保存", p.danger)
        }
        Spacer(Modifier.height(5.dp))
        val started = item.started.takeIf { it.isNotBlank() }?.replace('T', ' ')?.take(19) ?: "未记录"
        val source = item.source?.takeIf { it.isNotBlank() } ?: "未记录"
        val copied = item.copiedCount?.let { "$it / ${item.entryCount} 个" } ?: "未记录 / ${item.entryCount} 个"
        val verified = item.verifiedCount?.let { "$it 个" } ?: "未记录"
        val total = item.totalBytes?.let { bytes(it) } ?: "未记录"
        Label("开始 $started")
        PathText("来源 $source", maxLines = 1)
        Label("计划 ${item.entryCount} 个 · 总大小 $total")
        Label("已复制 $copied · 已校验 $verified")
        Spacer(Modifier.height(4.dp))
        PathText("目标 ${item.root}", maxLines = 1)
        val unfinished = item.failedCount + item.cancelledCount
        if (unfinished > 0) {
            Spacer(Modifier.height(6.dp))
            Action("查看未完成文件（$unfinished）", compact = true) { onSelect(true) }
        }
    }
}
