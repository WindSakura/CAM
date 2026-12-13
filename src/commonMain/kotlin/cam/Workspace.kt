package cam

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import io.github.suqi8.coui.kmp.basic.SmallTitle
import io.github.suqi8.coui.kmp.basic.Text
import io.github.suqi8.coui.kmp.basic.TextField
import io.github.suqi8.coui.kmp.basic.TextFieldMode
import io.github.suqi8.coui.kmp.squircle.SquircleShape
import io.github.suqi8.coui.kmp.theme.COUIRoundCorner
import io.github.suqi8.coui.kmp.theme.COUITheme
import io.github.suqi8.coui.kmp.window.WindowDialog

@Composable
fun Workspace(c: CamController) {
    Column(Modifier.fillMaxSize()) {
        SourcePanel(c)
        Spacer(Modifier.height(10.dp))
        ImportJourney(c.readiness)
        Spacer(Modifier.height(10.dp))
        BoxWithConstraints(Modifier.weight(1f)) {
            if (maxWidth >= 900.dp) {
                Row(Modifier.fillMaxSize(), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                    BatchPanel(c, Modifier.weight(1f).fillMaxHeight())
                    ScrollColumn(Modifier.width(370.dp).fillMaxHeight()) {
                        ImportPanel(c)
                        PreviewPanel(c)
                    }
                }
            } else {
                ScrollColumn(Modifier.fillMaxSize()) {
                    BatchPanel(c, Modifier.fillMaxWidth().height(340.dp))
                    ImportPanel(c)
                    PreviewPanel(c)
                }
            }
        }
    }
}

@Composable
private fun SourcePanel(c: CamController) {
    val state = c.state
    val source = state.source
    var draft by remember(source) { mutableStateOf(source) }
    val drives = state.drives
    Panel(Modifier.fillMaxWidth()) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(36.dp).background(LocalCamColors.current.selected, SquircleShape(COUIRoundCorner.M)), contentAlignment = Alignment.Center) {
                CamIcon("card", Modifier.size(20.dp))
            }
            Spacer(Modifier.width(11.dp))
            Column(Modifier.weight(1f)) {
                Text("素材来源", style = COUITheme.textStyles.bodyM, color = COUITheme.colorScheme.labelPrimary)
                val totalSourceBytes = remember(state.files) { state.files.sumOf { it.size } }
                Label(
                    if (state.scanned) "${state.files.size} 个素材  ·  ${bytes(totalSourceBytes)}"
                    else "存储卡、移动硬盘、本地文件夹或网络共享"
                )
            }
            Badge(when {
                c.operation == "scan" -> "扫描中"
                state.scanned -> "已扫描"
                else -> "待选择"
            })
            Spacer(Modifier.width(8.dp))
            Action("刷新设备", enabled = c.ready && !c.busy, compact = true) { c.refreshDrives() }
        }
        Spacer(Modifier.height(10.dp))
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            TextField(
                value = draft,
                onValueChange = { draft = it },
                modifier = Modifier.weight(1f).testTag("source-path"),
                singleLine = true,
                enabled = c.ready && !c.busy,
                backgroundMode = TextFieldMode.Rectangle,
                minHeight = 40.dp,
                label = if (c.isMacOs) "/Volumes/存储卡 或 本地文件夹路径" else "文件夹路径或 \\\\服务器\\共享",
                useLabelAsPlaceholder = true,
                showClearButton = true,
                cornerRadius = COUIRoundCorner.M,
                insideMargin = DpSize(12.dp, 8.dp),
                colors = camTextFieldColors(),
                textStyle = COUITheme.textStyles.bodyS.copy(color = COUITheme.colorScheme.labelPrimary),
            )
            Action("扫描", enabled = c.ready && !c.busy && draft.isNotBlank()) { c.scan(draft) }
            if (drives.isNotEmpty()) {
                val matchedDrive = drives.firstOrNull { it.path.equals(source, ignoreCase = true) }?.path ?: ""
                val driveOptions = buildList {
                    if (matchedDrive.isEmpty()) add("" to "选择已连接设备")
                    drives.forEach { drive ->
                        val detail = when {
                            drive.label.isNotBlank() -> "${drive.path} ${drive.label}"
                            drive.total != null -> "${drive.path} · ${bytes(drive.total)}"
                            else -> drive.path
                        }
                        add(drive.path to detail.trim())
                    }
                }
                Box(Modifier.width(260.dp)) {
                    Choice(
                        title = "存储设备",
                        options = driveOptions,
                        selected = matchedDrive,
                        enabled = !c.busy && c.ready,
                        onSelect = { picked -> if (picked.isNotBlank()) c.scan(picked) },
                    )
                }
            }
        }
    }
}

@Composable
private fun BatchPanel(c: CamController, modifier: Modifier) {
    val sourceFiles = c.state.files
    val allowedSet = remember(c.settings.categories) { c.settings.categories.toSet() }
    val files = remember(sourceFiles, allowedSet) { sourceFiles.filter { it.category in allowedSet } }
    val selectedSet = remember(c.state.selectedIds) { c.state.selectedIds.toSet() }
    MediaBrowser(
        files = files,
        batches = c.state.batches,
        selected = selectedSet,
        scanned = c.state.scanned,
        scanning = c.operation == "scan",
        enabled = c.ready && !c.busy && !c.closing,
        source = c.state.source,
        warnings = c.state.scanWarnings,
        reduceMotion = c.reduceMotion,
        totalSourceCount = sourceFiles.size,
        modifier = modifier,
        onSelect = c::select,
    )
}

@Composable
fun ImportPanel(c: CamController) {
    val enabled = c.ready && !c.transferring && c.operation != "scan" && !c.closing
    val s = c.settings
    Panel(Modifier.fillMaxWidth()) {
        SectionTitle("导入配置")
        Spacer(Modifier.height(12.dp))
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
                label = "设备名称",
                value = s.device,
                enabled = enabled,
                modifier = Modifier.weight(1f),
                placeholder = "例如 A7M4",
            ) { v -> c.updateSettings { it.copy(device = v) } }
        }
        Spacer(Modifier.height(12.dp))
        Choice(
            "批次间隔",
            listOf("30" to "30 分钟", "60" to "60 分钟", "90" to "90 分钟", "120" to "120 分钟", "240" to "240 分钟"),
            s.gapMinutes.toString(),
            enabled = enabled,
        ) { v -> c.updateSettings { it.copy(gapMinutes = v.toInt()) } }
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
        RuleLine()
        Label(availableCopyModes.getValue("dart"))
        Spacer(Modifier.height(4.dp))
        val plan = c.plan?.takeUnless { c.settingsDirty || c.operation == "scan" || c.operation == "plan" }
        Label("已选 ${c.state.selectedCount} 个  ·  ${bytes(c.state.selectedBytes)}")
        Label("目标可用空间：${if (plan?.freeBytes == null) "待预览" else bytes(plan.freeBytes)}")
        Spacer(Modifier.height(6.dp))
        Label("复制后逐文件校验 SHA-256；来源文件保留。")
    }
}

@Composable
fun PreviewPanel(c: CamController) {
    val plan = c.plan?.takeUnless { c.settingsDirty || c.operation == "scan" || c.operation == "plan" }
    var showAll by remember { mutableStateOf(false) }
    val entries = plan?.entries ?: emptyList()
    LaunchedEffect(plan) { if (plan == null) showAll = false }
    Panel(Modifier.fillMaxWidth()) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) { SectionTitle("目标路径预览") }
            if (entries.isNotEmpty()) Action("全部路径", compact = true) { showAll = true }
        }
        Spacer(Modifier.height(10.dp))
        if (plan == null) {
            Label(if (c.settingsDirty || c.operation == "plan") "正在更新预览…" else "选择素材并填写目标、项目、设备后生成真实路径。")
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
    WindowDialog(
        show = showAll,
        title = "完整目标路径",
        summary = "${entries.size} 个文件",
        onDismissRequest = { showAll = false },
    ) {
        Column {
            LazyColumn(Modifier.fillMaxWidth().heightIn(max = 450.dp)) {
                items(entries) { entry ->
                    Column(Modifier.padding(vertical = 10.dp)) {
                        Text(entry.relative, style = COUITheme.textStyles.bodyS, color = COUITheme.colorScheme.labelPrimary)
                        PathText("来源：${entry.source}")
                        PathText("目标：${entry.destination}", maxLines = 4)
                    }
                }
            }
            Spacer(Modifier.height(14.dp))
            Action("关闭", modifier = Modifier.fillMaxWidth()) { showAll = false }
        }
    }
}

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
