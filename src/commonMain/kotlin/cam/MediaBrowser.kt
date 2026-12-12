package cam

import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.suqi8.coui.kmp.basic.Checkbox
import io.github.suqi8.coui.kmp.basic.Text
import io.github.suqi8.coui.kmp.basic.TextField
import io.github.suqi8.coui.kmp.basic.TextFieldMode
import io.github.suqi8.coui.kmp.theme.COUITheme

enum class MediaView { All, Selected, Unselected }

private class IndexedMedia(
    val file: MediaFile,
    val lowerRelative: String,
)

private class VisibleBatchItem(
    val batch: MediaBatch,
    val ids: List<String>,
    val bytes: Long,
)

private class VisibleDateGroup(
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
    return files.filter { file ->
        val matchesView = when (view) {
            MediaView.All -> true
            MediaView.Selected -> file.id in selected
            MediaView.Unselected -> file.id !in selected
        }
        matchesView && (search.isEmpty() || file.relative.lowercase().contains(search))
    }
}

private fun filterIndexedMedia(
    indexed: List<IndexedMedia>,
    selected: Set<String>,
    query: String,
    view: MediaView,
): List<MediaFile> {
    val search = query.trim().lowercase()
    if (search.isEmpty() && view == MediaView.All) {
        return indexed.map { it.file }
    }
    val out = ArrayList<MediaFile>(indexed.size.coerceAtMost(256))
    for (item in indexed) {
        val id = item.file.id
        val matchesView = when (view) {
            MediaView.All -> true
            MediaView.Selected -> id in selected
            MediaView.Unselected -> id !in selected
        }
        if (matchesView && (search.isEmpty() || item.lowerRelative.contains(search))) {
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

@Composable
fun MediaBrowser(
    files: List<MediaFile>,
    batches: List<MediaBatch>,
    selected: Set<String>,
    scanned: Boolean,
    scanning: Boolean,
    enabled: Boolean,
    source: String,
    warnings: List<String>,
    reduceMotion: Boolean,
    totalSourceCount: Int = files.size,
    modifier: Modifier = Modifier,
    onSelect: (List<String>, Boolean) -> Unit,
) {
    var query by remember(source) { mutableStateOf("") }
    var view by remember(source) { mutableStateOf(MediaView.All) }
    val list = rememberLazyListState()
    val fileMap = remember(files) { files.associateBy { it.id } }
    val indexed = remember(files) { files.map { IndexedMedia(it, it.relative.lowercase()) } }
    val (selectedCount, selectedBytes) = remember(files, selected) {
        var count = 0
        var total = 0L
        for (file in files) {
            if (file.id in selected) {
                count++
                total += file.size
            }
        }
        count to total
    }
    val visible = remember(indexed, selected, query, view) {
        filterIndexedMedia(indexed, selected, query, view)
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
    val groups = remember(batches, visibleSet, fileMap) {
        val grouped = LinkedHashMap<String, MutableList<VisibleBatchItem>>()
        for (batch in batches) {
            val matching = ArrayList<String>()
            var batchBytes = 0L
            for (id in batch.ids) {
                if (id in visibleSet) {
                    matching.add(id)
                    batchBytes += fileMap[id]?.size ?: 0L
                }
            }
            if (matching.isNotEmpty()) {
                grouped.getOrPut(batch.date) { ArrayList() }
                    .add(VisibleBatchItem(batch, matching, batchBytes))
            }
        }
        grouped.map { (date, dateBatches) ->
            val dateIds = ArrayList<String>()
            for (item in dateBatches) {
                dateIds.addAll(item.ids)
            }
            VisibleDateGroup(date, dateIds, dateBatches)
        }
    }
    val narrowed = query.isNotBlank() || view != MediaView.All
    LaunchedEffect(query, view) { list.requestScrollToItem(0) }
    Panel(modifier) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                SectionTitle("日期与拍摄批次")
                Label("已选 $selectedCount 个  ·  ${bytes(selectedBytes)}")
            }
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
        Spacer(Modifier.height(10.dp))
        if (totalSourceCount > files.size) {
            Label("按导入类别隐藏 ${totalSourceCount - files.size} 个素材，可在导入配置中调整。")
            Spacer(Modifier.height(6.dp))
        }
        if (files.isNotEmpty()) {
            TextField(
                value = query,
                onValueChange = { query = it },
                modifier = Modifier.fillMaxWidth().testTag("media-search"),
                backgroundMode = TextFieldMode.Rectangle,
                minHeight = 38.dp,
                label = "搜索文件名或路径",
                useLabelAsPlaceholder = true,
                singleLine = true,
                cornerRadius = 11.dp,
                insideMargin = DpSize(12.dp, 7.dp),
                colors = camTextFieldColors(),
                textStyle = COUITheme.textStyles.bodyM.copy(fontSize = 13.sp, color = LocalCamColors.current.ink),
            )
            Spacer(Modifier.height(8.dp))
            Row(
                Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                listOf(
                    Triple(MediaView.All, "全部", files.size),
                    Triple(MediaView.Selected, "已选", selectedCount),
                    Triple(MediaView.Unselected, "未选", files.size - selectedCount),
                ).forEach { (mode, title, count) ->
                    MediaFilter("$title $count", mode == view, Modifier.testTag("media-view:$mode")) { view = mode }
                }
            }
            Spacer(Modifier.height(8.dp))
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Label("显示 ${visible.size} / ${files.size} 个", Modifier.weight(1f))
                if (narrowed) {
                    Text(
                        "清除筛选",
                        fontSize = 12.sp,
                        color = LocalCamColors.current.accent,
                        modifier = Modifier.testTag("clear-media-filter")
                            .clickable { query = ""; view = MediaView.All }
                            .padding(horizontal = 8.dp, vertical = 6.dp),
                    )
                }
            }
            if (hiddenSelected > 0) {
                Label("另有 $hiddenSelected 个已选素材被隐藏，仍会导入。", color = LocalCamColors.current.accent)
            }
        }
        if (visible.isEmpty()) {
            Spacer(Modifier.height(10.dp))
            EmptyContent(
                when {
                    scanning -> "正在查找素材"
                    files.isNotEmpty() -> "没有匹配的素材"
                    totalSourceCount > 0 -> "当前导入类别没有素材"
                    scanned -> "这个来源没有识别到素材"
                    else -> "先选择素材来源"
                },
                when {
                    scanning -> "扫描在本机进行，可以随时取消。"
                    files.isNotEmpty() -> "修改关键词或清除筛选；已选素材保持不变。"
                    totalSourceCount > 0 -> "在导入配置中勾选照片、视频或其他类别。"
                    scanned -> "检查所选目录，或选择另一张存储卡。"
                    else -> "支持照片、RAW、视频、代理与附属文件。"
                },
            )
        } else {
            LazyColumn(
                state = list,
                modifier = Modifier.weight(1f).fillMaxWidth(),
                contentPadding = PaddingValues(bottom = pageEdgeClearance),
            ) {
                groups.forEach { group ->
                    val dateIds = group.dateIds
                    item(key = "date:${group.date}") {
                        val dateState = remember(dateIds, selected) { selectionState(dateIds, selected) }
                        Row(Modifier.fillMaxWidth().padding(top = 12.dp, bottom = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                            Checkbox(dateState, onClick = { onSelect(dateIds, dateState != ToggleableState.On) }, enabled = enabled)
                            Spacer(Modifier.width(10.dp))
                            Text(group.date, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
                            Spacer(Modifier.weight(1f))
                            Label("${dateIds.size} 个显示项")
                        }
                    }
                    items(group.batches, key = { it.batch.id }) { item ->
                        MediaBatchRow(item.batch, item.ids, item.bytes, selected, fileMap, enabled, reduceMotion, onSelect)
                    }
                }
                item {
                    Spacer(Modifier.height(12.dp))
                    Label("无法读取拍摄时间时，逐文件标注“文件修改时间（备用）”。")
                    warnings.take(8).forEach { Label(it, color = LocalCamColors.current.danger) }
                }
            }
        }
    }
}

@Composable
private fun MediaFilter(label: String, selected: Boolean, modifier: Modifier = Modifier, onClick: () -> Unit) {
    val p = LocalCamColors.current
    Text(
        label,
        fontSize = 12.sp,
        fontWeight = FontWeight.Medium,
        color = if (selected) p.accent else p.muted,
        modifier = modifier.background(if (selected) p.selected else p.field, RoundedCornerShape(10.dp))
            .selectable(selected, role = Role.Tab, onClick = onClick).padding(horizontal = 13.dp, vertical = 8.dp),
    )
}

@Composable
private fun MediaBatchRow(
    batch: MediaBatch,
    ids: List<String>,
    batchBytes: Long,
    selected: Set<String>,
    fileMap: Map<String, MediaFile>,
    enabled: Boolean,
    reduceMotion: Boolean,
    onSelect: (List<String>, Boolean) -> Unit,
) {
    var expanded by remember(batch.id) { mutableStateOf(false) }
    var limit by remember(batch.id, ids) { mutableIntStateOf(80) }
    val batchState = remember(ids, selected) { selectionState(ids, selected) }
    val p = LocalCamColors.current
    Column(
        Modifier.fillMaxWidth().padding(vertical = 4.dp).background(p.field, RoundedCornerShape(12.dp))
            .animateContentSize(tween(if (reduceMotion) 0 else 150)).padding(horizontal = 12.dp, vertical = 10.dp),
    ) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Checkbox(batchState, onClick = { onSelect(ids, batchState != ToggleableState.On) }, enabled = enabled)
            Spacer(Modifier.width(10.dp))
            Column(Modifier.weight(1f).clickable { expanded = !expanded }) {
                Text("${batch.start} – ${batch.end}", fontSize = 13.sp, fontWeight = FontWeight.Medium)
                Label("${ids.size} 个素材  ·  ${bytes(batchBytes)}")
            }
            Action(if (expanded) "收起" else "查看", compact = true) { expanded = !expanded }
        }
        if (expanded) {
            Spacer(Modifier.height(8.dp))
            ids.take(limit).forEach { id ->
                val file = fileMap[id] ?: return@forEach
                Row(Modifier.fillMaxWidth().padding(vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Checkbox(
                        if (id in selected) ToggleableState.On else ToggleableState.Off,
                        modifier = Modifier.testTag("media-check:$id"),
                        onClick = { onSelect(listOf(id), id !in selected) },
                        enabled = enabled,
                    )
                    Spacer(Modifier.width(10.dp))
                    Column(Modifier.weight(1f)) {
                        Text(file.relative, fontSize = 12.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
                        Label("${file.dateLabel}  ·  ${categories[file.category] ?: file.category}  ·  ${bytes(file.size)}")
                    }
                }
            }
            if (ids.size > limit) Action("继续显示 ${minOf(80, ids.size - limit)} 个") { limit += 80 }
        }
    }
}
