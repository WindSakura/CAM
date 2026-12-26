package cam

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.suqi8.coui.kmp.basic.SmallTitle
import io.github.suqi8.coui.kmp.basic.Text
import io.github.suqi8.coui.kmp.theme.COUITheme
import io.github.suqi8.coui.kmp.window.WindowDialog

@Composable
fun Workspace(c: CamController) {
    Column(Modifier.fillMaxSize()) {
        SourcePanel(c)
        Spacer(Modifier.height(14.dp))
        BoxWithConstraints(Modifier.weight(1f)) {
            if (maxWidth >= 1300.dp) {
                Row(Modifier.fillMaxSize(), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                    BatchPanel(c, Modifier.weight(1f).fillMaxHeight())
                    ImportPanel(c, Modifier.width(350.dp).fillMaxHeight(), fillHeight = true)
                    PreviewPanel(
                        c,
                        0,
                        Modifier.width(350.dp).fillMaxHeight(),
                        fillHeight = true,
                        stage = c.readiness.stage,
                    )
                }
            } else if (maxWidth >= 900.dp) {
                Row(Modifier.fillMaxSize(), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                    BatchPanel(c, Modifier.weight(1f).fillMaxHeight())
                    ScrollColumn(Modifier.width(370.dp).fillMaxHeight()) {
                        ImportPanel(c)
                        PreviewPanel(c, page = 0, stage = c.readiness.stage)
                    }
                }
            } else {
                ScrollColumn(Modifier.fillMaxSize()) {
                    BatchPanel(c, Modifier.fillMaxWidth().height(340.dp))
                    ImportPanel(c)
                    PreviewPanel(c, page = 0, stage = c.readiness.stage)
                }
            }
        }
    }
}

private const val REFRESH_DRIVES = "\u0000refresh"

@Composable
private fun SourcePanel(c: CamController) {
    val state = c.state
    val source = state.source
    var draft by remember(source) { mutableStateOf(source) }
    val busy = !c.ready || c.busy || c.closing
    val totalSourceBytes = remember(state.files) { state.files.sumOf { it.size } }
    Panel(Modifier.fillMaxWidth()) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                StepTitle(
                    1,
                    "素材来源",
                    c.readiness.stage,
                    summary = when {
                        state.scanned -> "${state.files.size} 个素材  ·  ${bytes(totalSourceBytes)}"
                        source.isNotBlank() -> source
                        else -> "存储卡、磁盘、文件夹或网络位置"
                    },
                )
            }
            when {
                c.operation == "scan" -> Badge("扫描中")
                state.scanned -> Badge("已扫描")
            }
            if (state.scanned) {
                Spacer(Modifier.width(8.dp))
                val drives = state.drives
                val matchedDrive = drives.firstOrNull { it.path.equals(source, ignoreCase = true) }?.path ?: ""
                val driveOptions = buildList {
                    if (matchedDrive.isEmpty()) add("" to "切换存储卡或磁盘")
                    drives.forEach { drive ->
                        val detail = when {
                            drive.label.isNotBlank() -> "${drive.path} ${drive.label}"
                            drive.total != null -> "${drive.path} · ${bytes(drive.total)}"
                            else -> drive.path
                        }
                        add(drive.path to detail.trim())
                    }
                    add(REFRESH_DRIVES to if (c.refreshingDrives) "正在刷新列表…" else "刷新列表")
                }
                CamDropdown(
                    options = driveOptions,
                    selected = matchedDrive,
                    enabled = !busy,
                    modifier = Modifier.width(200.dp),
                    onSelect = { picked ->
                        when (picked) {
                            REFRESH_DRIVES -> if (!c.refreshingDrives) c.refreshDrives()
                            "" -> Unit
                            else -> c.scan(picked)
                        }
                    },
                )
            }
        }
        Spacer(Modifier.height(10.dp))
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            CamTextField(
                value = draft,
                onValueChange = { draft = it },
                modifier = Modifier.weight(1f).testTag("source-path"),
                enabled = !busy,
                label = if (c.isMacOs) "/Volumes/存储卡 或 本地文件夹路径" else "例如 D:\\拍摄素材 或 \\\\服务器\\共享",
                showClearButton = true,
            )
            Action("浏览…", enabled = !busy, primary = !state.scanned) { c.chooseDirectory(c::scan) }
            Action("扫描", enabled = !busy && draft.isNotBlank()) { c.scan(draft) }
        }
    }
}

@Composable
private fun BatchPanel(c: CamController, modifier: Modifier) {
    val sourceFiles = c.state.files
    val allowedSet = remember(c.settings.categories) { c.settings.categories.toSet() }
    val files = remember(sourceFiles, allowedSet) { sourceFiles.filter { it.category in allowedSet } }
    val selectedSet = c.selectedIds
    val enabled = c.ready && !c.busy && !c.submitting && !c.closing
    MediaBrowser(
        files = files,
        batches = c.state.batches,
        selected = selectedSet,
        scanned = c.state.scanned,
        scanning = c.operation == "scan",
        enabled = enabled,
        source = c.state.source,
        stage = c.readiness.stage,
        warnings = c.state.scanWarnings,
        totalSourceCount = sourceFiles.size,
        gapMinutes = c.settings.gapMinutes,
        onGapChange = { value -> c.updateSettings { it.copy(gapMinutes = value) } },
        drives = c.state.drives,
        refreshingDrives = c.refreshingDrives,
        onPickDrive = { path -> c.scan(path) },
        onRefreshDrives = { c.refreshDrives() },
        modifier = modifier,
        onSelect = c::select,
    )
}

@Composable
fun ImportPanel(c: CamController, modifier: Modifier = Modifier.fillMaxWidth(), fillHeight: Boolean = false) {
    Panel(modifier) {
        StepTitle(3, "导入配置", c.readiness.stage)
        PanelBody(fillHeight, top = 12.dp) { ImportPanelBody(c) }
    }
}

@Composable
private fun ColumnScope.PanelBody(fillHeight: Boolean, top: Dp, content: @Composable ColumnScope.() -> Unit) {
    if (fillHeight) {
        Column(Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState())) {
            Spacer(Modifier.height(top))
            content()
            Spacer(Modifier.height(pageEdgeClearance))
        }
    } else {
        Spacer(Modifier.height(top))
        content()
    }
}

@Composable
private fun ImportPanelBody(c: CamController) {
    val enabled = c.ready && !c.busy && !c.submitting && !c.closing
    val s = c.settings
    val p = LocalCamColors.current
    val destination = s.destination.trim()
    val plan = c.plan?.takeUnless { c.settingsDirty || c.selectionPending || c.operation == "scan" || c.operation == "plan" }
    val space = c.destinationSpace
    val freeBytes = space.freeBytes
    val selectedBytes = when {
        plan != null && plan.totalBytes > 0L -> plan.totalBytes
        c.state.selectedBytes > 0L -> c.state.selectedBytes
        plan != null -> plan.entries.sumOf { it.size }
        else -> 0L
    }
    val requiredBytes = destinationRequiredBytes(selectedBytes)
    val insufficient = destination.isNotEmpty() && c.state.selectedCount > 0 &&
        destinationSpaceInsufficient(freeBytes, selectedBytes)
    Row(verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Field(
            label = "目标素材库",
            value = s.destination,
            enabled = enabled,
            modifier = Modifier.weight(1f),
            placeholder = if (c.isMacOs) "/Volumes/素材库" else "例如 D:\\素材库",
        ) { dest -> c.updateSettings { it.copy(destination = dest) } }
        Action("选择", enabled) { c.chooseDirectory { dest -> c.updateSettings { it.copy(destination = dest) } } }
    }
    Spacer(Modifier.height(10.dp))
    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Field(
            label = "项目名称",
            value = s.project,
            enabled = enabled,
            modifier = Modifier.weight(1f),
            placeholder = "例如 商业拍摄",
        ) { v -> c.updateSettings { it.copy(project = v) } }
        Field(
            label = "相机名称",
            value = s.device,
            enabled = enabled,
            modifier = Modifier.weight(1f),
            placeholder = "例如 A7M4",
        ) { v -> c.updateSettings { it.copy(device = v) } }
    }
    Spacer(Modifier.height(12.dp))
    SmallTitle(
        text = "需要导入的类别",
        insideMargin = PaddingValues(top = 10.dp, bottom = 4.dp),
    )
    categories.entries.chunked(2).forEach { row ->
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            row.forEach { (key, label) ->
                val checked = key in s.categories
                CheckRow(label, if (checked) ToggleableState.On else ToggleableState.Off, enabled, Modifier.weight(1f)) {
                    val next = if (checked) s.categories - key else s.categories + key
                    c.updateSettings { it.copy(categories = next) }
                }
            }
        }
    }
    val excluded = categories.entries.filter { it.key !in s.categories }.map { it.value }
    Spacer(Modifier.height(4.dp))
    Label(if (excluded.isEmpty()) "全部类别均导入" else "未导入：${excluded.joinToString("、")}")
    Spacer(Modifier.height(2.dp))
    Label("代理视频含 LRF/LRV 及代理目录视频；附属文件含 XML、SRT、XMP。")
    RuleLine()
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Label("归档方案：${archiveSchemeName(s.rules)}", Modifier.weight(1f))
        Action("修改", compact = true, enabled = !c.closing) { c.navigate(1) }
    }
    Spacer(Modifier.height(6.dp))
    when {
        destination.isEmpty() -> Label("目标可用空间：填写目标素材库后读取")
        insufficient -> Label(
            "目标可用空间不足：可用 ${bytes(freeBytes ?: 0L)}，需要 ${bytes(requiredBytes)}（含 1 MB 预留）",
            color = p.danger,
        )
        space.probing -> Label("目标可用空间：读取中…")
        space.error != null -> Label(
            "目标可用空间：${space.error}",
            color = p.danger,
        )
        freeBytes != null -> Label("目标可用空间：${bytes(freeBytes)}")
        else -> Label("目标可用空间：未知")
    }
}

@Composable
fun PreviewPanel(
    c: CamController,
    page: Int,
    modifier: Modifier = Modifier.fillMaxWidth(),
    fillHeight: Boolean = false,
    stage: Int? = null,
) {
    val plan = c.plan?.takeUnless { c.settingsDirty || c.selectionPending || c.operation == "scan" || c.operation == "plan" }
    val entries = plan?.entries ?: emptyList()
    LaunchedEffect(plan == null, c.page) { if (c.page == page && plan == null) c.previewDialog = false }
    Panel(modifier) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                if (stage != null) StepTitle(4, "目标路径预览", stage) else SectionTitle("目标路径预览")
            }
            if (entries.isNotEmpty()) Action("全部路径", compact = true) { c.previewDialog = true }
        }
        PanelBody(fillHeight, top = 10.dp) { PreviewPanelBody(c, plan, entries) }
    }
    WindowDialog(
        show = c.page == page && c.previewDialog && plan != null,
        title = "完整目标路径",
        summary = "${entries.size} 个文件",
        onDismissRequest = { c.previewDialog = false },
    ) {
        Column {
            LazyColumn(Modifier.fillMaxWidth().heightIn(max = 450.dp)) {
                items(entries, key = { it.id }, contentType = { "preview" }) { entry ->
                    Column(Modifier.padding(vertical = 10.dp)) {
                        Text(entry.relative, style = COUITheme.textStyles.bodyS, color = COUITheme.colorScheme.labelPrimary)
                        PathText("来源：${entry.source}")
                        PathText("目标：${entry.destination}", maxLines = 4)
                    }
                }
            }
            Spacer(Modifier.height(14.dp))
            Action("关闭", modifier = Modifier.fillMaxWidth()) { c.previewDialog = false }
        }
    }
}

@Composable
private fun PreviewPanelBody(c: CamController, plan: ArchivePlan?, entries: List<PlanEntry>) {
    if (plan == null) {
        when {
            c.settingsSaveError != null || c.selectionSaveFailed -> {
                Label("保存失败，预览待更新。")
                Action("重试并更新预览", enabled = !c.busy && !c.submitting && !c.closing, compact = true, onClick = c::retryPreview)
            }
            c.settingsDirty || c.selectionPending || c.operation == "plan" -> Label("正在更新预览…")
            !c.state.error.isNullOrBlank() -> Label(
                c.state.error.orEmpty(),
                color = LocalCamColors.current.danger,
            )
            else -> Label("选择素材并填写目标、项目、相机名称后生成真实路径。")
        }
    } else {
        PathText(plan.root)
        Spacer(Modifier.height(12.dp))
        val tree = remember(plan.id) { previewTree(entries.take(12).map { it.relative }) }
        tree.forEach { node ->
            Row(Modifier.padding(start = (node.depth.coerceAtMost(5) * 12).dp, top = 5.dp), verticalAlignment = Alignment.CenterVertically) {
                CamIcon(if (node.folder) "folder" else "file", Modifier.size(15.dp))
                Spacer(Modifier.width(7.dp))
                Text(node.name, style = COUITheme.textStyles.bodyXS, color = COUITheme.colorScheme.labelPrimary, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        if (entries.size > 12) {
            Spacer(Modifier.height(9.dp))
            Label("预览前 12 个文件，共 ${entries.size} 个；点击“全部路径”查看完整路径。")
        }
        plan.warnings.take(8).forEach {
            Spacer(Modifier.height(8.dp))
            Label(it, color = LocalCamColors.current.danger)
        }
        if (plan.warnings.size > 8) {
            Spacer(Modifier.height(8.dp))
            Label("还有 ${plan.warnings.size - 8} 条提示未展开")
        }
    }
}

private val presetGaps = listOf(30, 60, 90, 120, 240)

internal fun gapOptions(current: Int): List<Pair<String, String>> =
    (if (current in presetGaps) presetGaps else (presetGaps + current).sorted())
        .map { it.toString() to "$it 分钟" }

@Immutable
data class TreeLine(val name: String, val depth: Int, val folder: Boolean)

fun previewTree(paths: List<String>): List<TreeLine> {
    val seen = mutableSetOf<String>()
    val result = mutableListOf<TreeLine>()
    paths.sorted().forEach { path ->
        val parts = path.split('\\', '/')
        parts.forEachIndexed { depth, name ->
            val key = parts.take(depth + 1).joinToString("/")
            if (seen.add(key)) result.add(TreeLine(name, depth, depth < parts.lastIndex))
        }
    }
    return result
}
