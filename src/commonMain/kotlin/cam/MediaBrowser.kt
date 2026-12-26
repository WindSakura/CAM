package cam

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import io.github.suqi8.coui.kmp.basic.BasicComponent
import io.github.suqi8.coui.kmp.basic.CardListGroup
import io.github.suqi8.coui.kmp.basic.Checkbox
import io.github.suqi8.coui.kmp.basic.Chip
import io.github.suqi8.coui.kmp.basic.HorizontalDivider
import io.github.suqi8.coui.kmp.basic.Text
import io.github.suqi8.coui.kmp.theme.COUITheme
import kotlinx.coroutines.delay

enum class MediaView { All, Selected, Unselected }

private class IndexedMedia(
    val file: MediaFile,
    val lowerRelative: String,
)

internal class VisibleBatchItem(
    val batch: MediaBatch,
    val key: String,
    val ids: List<String>,
    val bytes: Long,
)

internal class VisibleDateGroup(
    val date: String,
    val dateIds: List<String>,
    val batches: List<VisibleBatchItem>,
)

fun visibleMedia(
    files: List<MediaFile>,
    selected: Set<String>,
    query: String,
    view: MediaView,
): List<MediaFile> {
    val search = query.trim().lowercase()
    if (search.isEmpty() && view == MediaView.All) return files
    return files.filter { file -> matchesMedia(file.id, selected, search, view) { file.relative.lowercase() } }
}

private inline fun matchesMedia(id: String, selected: Set<String>, search: String, view: MediaView, path: () -> String): Boolean {
    val matchesView = when (view) {
        MediaView.All -> true
        MediaView.Selected -> id in selected
        MediaView.Unselected -> id !in selected
    }
    return matchesView && (search.isEmpty() || path().contains(search))
}

private fun filterIndexedMedia(
    indexed: List<IndexedMedia>,
    selected: Set<String>,
    query: String,
    view: MediaView,
): List<MediaFile> {
    val search = query.trim().lowercase()
    val out = ArrayList<MediaFile>(indexed.size.coerceAtMost(256))
    for (item in indexed) {
        if (matchesMedia(item.file.id, selected, search, view) { item.lowerRelative }) {
            out.add(item.file)
        }
    }
    return out
}

private fun selectionState(ids: List<String>, selected: Set<String>): ToggleableState {
    var count = 0
    for (id in ids) {
        if (id in selected) count++
    }
    return when {
        count == 0 -> ToggleableState.Off
        count == ids.size -> ToggleableState.On
        else -> ToggleableState.Indeterminate
    }
}

internal fun groupVisibleMedia(batches: List<MediaBatch>, visible: Set<String>, files: Map<String, MediaFile>): List<VisibleDateGroup> {
    val grouped = LinkedHashMap<String, MutableList<VisibleBatchItem>>()
    val occurrences = HashMap<String, Int>()
    val seen = HashSet<String>()
    for (batch in batches) {
        val occurrence = occurrences[batch.id] ?: 0
        occurrences[batch.id] = occurrence + 1
        val matching = ArrayList<String>()
        var batchBytes = 0L
        for (id in batch.ids) {
            val file = files[id] ?: continue
            if (id in visible && seen.add(id)) {
                matching.add(id)
                batchBytes += file.size
            }
        }
        if (matching.isNotEmpty()) {
            grouped.getOrPut(batch.date) { ArrayList() }
                .add(VisibleBatchItem(batch, "$occurrence:${batch.id}", matching, batchBytes))
        }
    }
    return grouped.map { (date, dateBatches) ->
        val dateIds = ArrayList<String>()
        for (item in dateBatches) dateIds.addAll(item.ids)
        VisibleDateGroup(date, dateIds, dateBatches)
    }
}

@Composable
fun MediaBrowser(
    files: List<MediaFile>,
    batches: List<MediaBatch>,
    selected: Set<String>,
    scanned: Boolean,
    scanning: Boolean,
    enabled: Boolean,
    source: String,
    stage: Int,
    warnings: List<String>,
    totalSourceCount: Int = files.size,
    modifier: Modifier = Modifier,
    onSelect: (List<String>, Boolean) -> Unit,
    gapMinutes: Int,
    onGapChange: (Int) -> Unit,
    drives: List<DriveInfo>,
    refreshingDrives: Boolean,
    onPickDrive: (String) -> Unit,
    onRefreshDrives: () -> Unit,
) {
    var query by remember(source) { mutableStateOf("") }
    var debouncedQuery by remember(source) { mutableStateOf("") }
    val pendingQuery = query
    LaunchedEffect(source, pendingQuery) {
        if (pendingQuery.isNotBlank()) {
            delay(150)
            if (query == pendingQuery) debouncedQuery = pendingQuery
        }
    }
    var view by remember(source) { mutableStateOf(MediaView.All) }
    var expandedBatches by remember(source, batches) { mutableStateOf(emptySet<String>()) }
    val list = rememberLazyListState()
    val fileMap = remember(files) { files.associateBy { it.id } }
    val uniqueFiles = remember(files, fileMap) { if (fileMap.size == files.size) files else fileMap.values.toList() }
    val indexed = remember(uniqueFiles) { uniqueFiles.map { IndexedMedia(it, it.relative.lowercase()) } }
    val (selectedCount, selectedBytes) = remember(uniqueFiles, selected) {
        var count = 0
        var total = 0L
        for (file in uniqueFiles) {
            if (file.id in selected) {
                count++
                total += file.size
            }
        }
        count to total
    }
    val filterSelection = if (view == MediaView.All) emptySet() else selected
    val visible = remember(uniqueFiles, indexed, filterSelection, debouncedQuery, view) {
        if (view == MediaView.All && debouncedQuery.isBlank()) uniqueFiles
        else filterIndexedMedia(indexed, filterSelection, debouncedQuery, view)
    }
    val visibleIds = remember(visible) { visible.map { it.id } }
    val visibleSet = remember(visibleIds) { visibleIds.toHashSet() }
    val visibleSelectedCount = remember(visibleIds, selected) {
        var count = 0
        for (id in visibleIds) {
            if (id in selected) count++
        }
        count
    }
    val allVisibleSelected = visibleIds.isNotEmpty() && visibleSelectedCount == visibleIds.size
    val hiddenSelected = selectedCount - visibleSelectedCount
    val groups = remember(batches, visibleSet, fileMap) { groupVisibleMedia(batches, visibleSet, fileMap) }
    val gapItems = remember(gapMinutes) { gapOptions(gapMinutes) }
    val narrowed = debouncedQuery.isNotBlank() || view != MediaView.All
    LaunchedEffect(source, debouncedQuery, view) { list.requestScrollToItem(0) }
    Panel(modifier) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                StepTitle(2, "日期与拍摄批次", stage, summary = "已选 $selectedCount 个  ·  ${bytes(selectedBytes)}")
            }
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Label("批次间隔")
                CamDropdown(
                    options = gapItems,
                    selected = gapMinutes.toString(),
                    enabled = enabled,
                    modifier = Modifier.width(132.dp),
                    onSelect = { value -> value.toIntOrNull()?.let(onGapChange) },
                )
                if (visibleIds.isNotEmpty()) {
                    Action(
                        if (allVisibleSelected) (if (narrowed) "取消显示项" else "取消全选")
                        else (if (narrowed) "全选显示项" else "全选"),
                        enabled = enabled,
                        compact = true,
                        modifier = Modifier.testTag("select-visible"),
                    ) { onSelect(visibleIds, !allVisibleSelected) }
                }
            }
        }
        Spacer(Modifier.height(10.dp))
        if (totalSourceCount > files.size) {
            Label("按导入类别隐藏 ${totalSourceCount - files.size} 个素材，可在导入配置中调整。")
            Spacer(Modifier.height(6.dp))
        }
        if (files.isNotEmpty()) {
            CamTextField(
                value = query,
                onValueChange = {
                    query = it
                    if (it.isBlank()) debouncedQuery = ""
                },
                modifier = Modifier.fillMaxWidth().testTag("media-search"),
                label = "搜索文件名或路径",
                showClearButton = true,
                minHeight = 38.dp,
                insideMargin = DpSize(12.dp, 7.dp),
            )
            Spacer(Modifier.height(8.dp))
            Row(
                Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                listOf(
                    Triple(MediaView.All, "全部", uniqueFiles.size),
                    Triple(MediaView.Selected, "已选", selectedCount),
                    Triple(MediaView.Unselected, "未选", uniqueFiles.size - selectedCount),
                ).forEach { (mode, title, count) ->
                    Chip(
                        selected = mode == view,
                        onClick = { view = mode },
                        label = title,
                        count = count.toString(),
                        colors = camChipColors(mode == view),
                        modifier = Modifier.testTag("media-view:$mode"),
                    )
                }
            }
            if (narrowed) {
                Spacer(Modifier.height(8.dp))
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Label("显示 ${visible.size} / ${uniqueFiles.size} 个", Modifier.weight(1f))
                    Text(
                        "清除筛选",
                        style = COUITheme.textStyles.description,
                        color = LocalCamColors.current.accent,
                        modifier = Modifier.testTag("clear-media-filter")
                            .clickable {
                                query = ""
                                debouncedQuery = ""
                                view = MediaView.All
                            }
                            .padding(horizontal = 8.dp, vertical = 4.dp),
                    )
                }
            }
            if (hiddenSelected > 0) {
                Label("另有 $hiddenSelected 个已选素材被隐藏，仍会导入。", color = LocalCamColors.current.accent)
            }
        }
        if (visible.isEmpty()) {
            warnings.take(3).forEach { Label(it, color = LocalCamColors.current.danger) }
            if (!scanned && !scanning) {
                Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                    SourceChooser(
                        drives = drives,
                        source = source,
                        enabled = enabled,
                        refreshing = refreshingDrives,
                        onPick = onPickDrive,
                        onRefresh = onRefreshDrives,
                    )
                }
            } else {
                Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                    EmptyContent(
                        when {
                            scanning -> "正在查找素材"
                            files.isNotEmpty() -> "没有匹配的素材"
                            totalSourceCount > 0 -> "当前导入类别没有素材"
                            scanned -> "这个来源没有识别到素材"
                            else -> "选择存储卡或磁盘"
                        },
                        when {
                            scanning -> "扫描在本机进行，可以随时取消。"
                            files.isNotEmpty() -> "修改关键词或清除筛选；已选素材保持不变。"
                            totalSourceCount > 0 -> "在导入配置中勾选需要导入的类别。"
                            scanned -> "检查所选目录，或选择另一张存储卡或磁盘。"
                            else -> "使用上方路径或选择素材来源。"
                        },
                    )
                }
            }
        } else {
            Spacer(Modifier.height(8.dp))
            HorizontalDivider(color = LocalCamColors.current.line.copy(alpha = 0.65f))
            LazyColumn(
                state = list,
                modifier = Modifier.weight(1f).fillMaxWidth(),
                contentPadding = PaddingValues(top = 8.dp, bottom = pageEdgeClearance),
            ) {
                groups.forEach { group ->
                    val dateIds = group.dateIds
                    item(key = "date:${group.date}", contentType = "date") {
                        val dateState = remember(dateIds, selected) { selectionState(dateIds, selected) }
                        Row(Modifier.fillMaxWidth().padding(top = 12.dp, bottom = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                            Checkbox(
                                dateState,
                                onClick = { onSelect(dateIds, dateState != ToggleableState.On) },
                                enabled = enabled,
                                colors = camCheckboxColors(),
                            )
                            Spacer(Modifier.width(10.dp))
                            Text(group.date, style = COUITheme.textStyles.bodyL, color = COUITheme.colorScheme.labelPrimary)
                            Spacer(Modifier.weight(1f))
                            Label("${dateIds.size} 个显示项")
                        }
                    }
                    group.batches.forEach { batch ->
                        val id = batch.key
                        val expanded = id in expandedBatches
                        item(key = "batch:$id", contentType = "batch") {
                            MediaBatchRow(batch, selected, enabled, expanded, onSelect) {
                                expandedBatches = if (expanded) expandedBatches - id else expandedBatches + id
                            }
                        }
                        if (expanded) {
                            items(batch.ids, key = { "file:$it" }, contentType = { "file" }) { fileId ->
                                fileMap[fileId]?.let { file ->
                                    MediaFileRow(file, fileId in selected, enabled, onSelect)
                                }
                            }
                        }
                    }
                }
                item(key = "scan-warnings", contentType = "warnings") {
                    Spacer(Modifier.height(12.dp))
                    Label("无法读取拍摄时间时，逐文件标注“文件修改时间（备用）”。")
                    warnings.take(8).forEach { Label(it, color = LocalCamColors.current.danger) }
                }
            }
        }
    }
}

@Composable
private fun SourceChooser(
    drives: List<DriveInfo>,
    source: String,
    enabled: Boolean,
    refreshing: Boolean,
    onPick: (String) -> Unit,
    onRefresh: () -> Unit,
) {
    val scheme = COUITheme.colorScheme
    val p = LocalCamColors.current
    Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(bottom = pageEdgeClearance)) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(
                "选择存储卡或磁盘",
                modifier = Modifier.weight(1f),
                style = COUITheme.textStyles.bodyM,
                color = p.ink,
            )
            Action(if (refreshing) "刷新中…" else "刷新", enabled = enabled && !refreshing, compact = true, onClick = onRefresh)
        }
        Spacer(Modifier.height(8.dp))
        if (drives.isEmpty()) {
            EmptyContent("未检测到存储卡或磁盘", "可在上方输入路径，或使用「选择素材来源」。")
        } else {
            CardListGroup {
                drives.forEach { drive ->
                    item(key = drive.path) {
                        val selected = drive.path.equals(source, ignoreCase = true)
                        val detail = buildList {
                            if (drive.label.isNotBlank()) add(drive.label)
                            drive.total?.let { add("总容量 ${bytes(it)}") }
                            drive.free?.let { add("可用 ${bytes(it)}") }
                        }.joinToString(" · ").ifBlank { "已连接的存储位置" }
                        BasicComponent(
                            modifier = Modifier.fillMaxWidth(),
                            title = drive.path,
                            summary = detail,
                            startAction = {
                                CamIcon("card", Modifier.size(20.dp), if (selected) p.accent else p.muted)
                            },
                            endActions = {
                                if (selected) {
                                    Text(
                                        "已选择",
                                        style = COUITheme.textStyles.caption,
                                        color = p.accent,
                                    )
                                    Spacer(Modifier.width(4.dp))
                                }
                                CamIcon("chevron", Modifier.size(16.dp), if (selected) p.accent else p.muted)
                            },
                            onClick = { if (enabled) onPick(drive.path) },
                            enabled = enabled,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun MediaBatchRow(
    item: VisibleBatchItem,
    selected: Set<String>,
    enabled: Boolean,
    expanded: Boolean,
    onSelect: (List<String>, Boolean) -> Unit,
    onExpand: () -> Unit,
) {
    val batch = item.batch
    val batchState = remember(item.ids, selected) { selectionState(item.ids, selected) }
    val scheme = COUITheme.colorScheme
    Row(
        Modifier.fillMaxWidth().padding(vertical = 4.dp)
            .background(scheme.container8, camShapeMedium)
            .padding(horizontal = 12.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Checkbox(
            batchState,
            onClick = { onSelect(item.ids, batchState != ToggleableState.On) },
            enabled = enabled,
            colors = camCheckboxColors(),
        )
        Spacer(Modifier.width(10.dp))
        Column(Modifier.weight(1f)) {
            Text("${batch.start} – ${batch.end}", style = COUITheme.textStyles.bodyS, color = scheme.labelPrimary)
            Label("${item.ids.size} 个素材  ·  ${bytes(item.bytes)}")
        }
        Action(if (expanded) "收起" else "查看", compact = true, containerColor = scheme.cardBackground, onClick = onExpand)
    }
}

@Composable
private fun MediaFileRow(file: MediaFile, checked: Boolean, enabled: Boolean, onSelect: (List<String>, Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        Checkbox(
            if (checked) ToggleableState.On else ToggleableState.Off,
            modifier = Modifier.testTag("media-check:${file.id}"),
            onClick = { onSelect(listOf(file.id), !checked) },
            enabled = enabled,
            colors = camCheckboxColors(),
        )
        Spacer(Modifier.width(10.dp))
        Column(Modifier.weight(1f)) {
            Text(file.relative, style = COUITheme.textStyles.bodyXS, color = COUITheme.colorScheme.labelPrimary, maxLines = 2, overflow = TextOverflow.Ellipsis)
            Label("${file.dateLabel}  ·  ${categories[file.category] ?: file.category}  ·  ${bytes(file.size)}")
        }
    }
}
