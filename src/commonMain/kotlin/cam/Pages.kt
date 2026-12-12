package cam

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp
import io.github.suqi8.coui.kmp.basic.Text
import io.github.suqi8.coui.kmp.squircle.SquircleShape
import io.github.suqi8.coui.kmp.theme.COUIRoundCorner
import io.github.suqi8.coui.kmp.theme.COUITheme
import io.github.suqi8.coui.kmp.window.WindowDialog

@Composable
fun StructurePage(c: CamController) {
    val rules = c.settings.rules
    val enabled = c.ready && !c.transferring && c.operation != "scan"
    ScrollColumn(Modifier.fillMaxSize()) {
        Panel(Modifier.fillMaxWidth()) {
            SectionTitle("归档方案", "选择目录生成方式，所有变更先更新预览。")
            Spacer(Modifier.height(18.dp))
            Choice(
                "目录方案",
                listOf("organized" to "推荐归档", "original" to "保留原卡目录结构"),
                rules.mode,
                enabled = enabled,
            ) { mode -> c.updateRules { it.copy(mode = mode) } }
            Spacer(Modifier.height(17.dp))
            if (rules.mode != "original") {
                val selected = rules.layers
                Label("当前层级：${selected.joinToString(" / ") { layers[it] ?: it }}")
                Spacer(Modifier.height(10.dp))
                selected.forEachIndexed { index, key ->
                    Row(Modifier.fillMaxWidth().padding(vertical = 7.dp), verticalAlignment = Alignment.CenterVertically) {
                        Badge("${index + 1}")
                        Spacer(Modifier.width(12.dp))
                        Text(layers[key] ?: key, Modifier.weight(1f), style = COUITheme.textStyles.bodyM, color = COUITheme.colorScheme.labelPrimary)
                        Action("上移", enabled && index > 0, compact = true) {
                            val next = selected.toMutableList()
                            val tmp = next[index - 1]
                            next[index - 1] = next[index]
                            next[index] = tmp
                            c.updateRules { it.copy(layers = next) }
                        }
                        Spacer(Modifier.width(8.dp))
                        Action("移除", enabled, compact = true) { c.updateRules { it.copy(layers = selected - key) } }
                    }
                }
                val missing = layers.keys.filterNot { it in selected }
                if (missing.isNotEmpty()) {
                    Spacer(Modifier.height(10.dp))
                    Choice("添加目录层级", missing.map { it to layers.getValue(it) }, "", enabled) { add ->
                        c.updateRules { it.copy(layers = selected + add) }
                    }
                }
            } else {
                Label("在目标素材库的项目 / 设备目录下保留来源相对目录。文件命名模板仍可单独设置。")
            }
            RuleLine()
            ToggleRow("按照片格式分类", "例如 JPG、ARW、DNG 分别存放。", rules.separatePhotos, enabled) { v ->
                c.updateRules { it.copy(separatePhotos = v) }
            }
            ToggleRow("附属文件单独存放", "XML、SRT、XMP 等归入附属文件目录；LRF 保持代理分类。", rules.separateSidecars, enabled) { v ->
                c.updateRules { it.copy(separateSidecars = v) }
            }
            ToggleRow("将 LRF 扩展名改为 .mp4", "仅重命名文件，不进行转码。", rules.renameLrf, enabled) { v ->
                c.updateRules { it.copy(renameLrf = v) }
            }
        }
        Panel(Modifier.fillMaxWidth()) {
            SectionTitle("文件命名", "留空时保留原文件名。无效路径字符会替换为下划线。")
            Spacer(Modifier.height(17.dp))
            Field(
                label = "命名模板",
                value = rules.filename,
                enabled = enabled,
                placeholder = "留空保留原文件名，例如 {date}_{original}",
            ) { v -> c.updateRules { it.copy(filename = v) } }
            Spacer(Modifier.height(11.dp))
            Label("可用字段：{date}、{time}、{device}、{model}、{original}；扩展名由 CAM 保留。")
            Label("同批同名文件分配序号；目标已有文件先确认内容，一致才跳过，不一致另存。")
        }
        PreviewPanel(c)
    }
}

@Composable
fun HistoryPage(c: CamController) {
    var chosen by remember { mutableStateOf<ImportReport?>(null) }
    val report = c.report
    val history = c.state.history
    val records = report?.entries ?: emptyList()
    val logs = c.state.logs
    val live = c.activity?.message.orEmpty()
    Column(Modifier.fillMaxSize()) {
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Action("复制日志", onClick = c::copyLogs)
            Action("导出日志", onClick = c::exportLogs)
            Action("打开清单目录", enabled = c.dataDirectory.isNotEmpty()) { c.openDirectory("${c.dataDirectory}/manifests") }
        }
        Spacer(Modifier.height(18.dp))
        BoxWithConstraints(Modifier.weight(1f)) {
            if (maxWidth >= 900.dp) {
                Row(Modifier.fillMaxSize(), horizontalArrangement = Arrangement.spacedBy(18.dp)) {
                    LogPanel(logs, live, records, Modifier.weight(1f).fillMaxHeight())
                    HistoryPanel(history, Modifier.width(330.dp).fillMaxHeight()) { chosen = it }
                }
            } else {
                ScrollColumn(Modifier.fillMaxSize()) {
                    LogPanel(logs, live, records, Modifier.fillMaxWidth().height(330.dp))
                    HistoryPanel(history, Modifier.fillMaxWidth().height(300.dp)) { chosen = it }
                }
            }
        }
    }
    WindowDialog(
        show = chosen != null,
        title = chosen?.let { statusLabel(it.status) },
        summary = chosen?.started,
        onDismissRequest = { chosen = null },
    ) {
        val current = chosen
        Column {
            if (current != null) {
                PathText(current.root)
                PathText("清单：${current.manifestPath}", maxLines = 3)
                Spacer(Modifier.height(15.dp))
                LazyColumn(Modifier.heightIn(max = 380.dp)) {
                    items(current.entries) { FileResult(it) }
                }
                Spacer(Modifier.height(15.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Action("打开目标目录", modifier = Modifier.weight(1f)) { c.openDirectory(current.root) }
                    Action("关闭", modifier = Modifier.weight(1f)) { chosen = null }
                }
            }
        }
    }
}

@Composable
private fun LogPanel(logs: List<String>, live: String, records: List<ReportEntry>, modifier: Modifier) {
    val list = rememberLazyListState()
    Panel(modifier) {
        SectionTitle("当前任务日志", "复制完成与内容校验分别记录。")
        Spacer(Modifier.height(15.dp))
        LazyColumn(
            state = list,
            modifier = Modifier.weight(1f).fillMaxWidth(),
            contentPadding = PaddingValues(bottom = pageEdgeClearance),
        ) {
            if (logs.isEmpty() && records.isEmpty()) item { Label("尚无传输日志。完成扫描或开始导入后在这里查看。") }
            items(logs) { line -> Text(line, style = COUITheme.textStyles.bodyXS, color = COUITheme.colorScheme.labelPrimary, modifier = Modifier.padding(vertical = 5.dp)) }
            if (live.isNotEmpty() && logs.lastOrNull()?.contains(live) != true) item { Label(live) }
            items(records) { FileResult(it) }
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
private fun HistoryPanel(history: List<ImportReport>, modifier: Modifier, onSelect: (ImportReport) -> Unit) {
    val list = rememberLazyListState()
    Panel(modifier) {
        SectionTitle("导入记录", "最近 100 次任务，清单长期保存在本机。")
        Spacer(Modifier.height(15.dp))
        LazyColumn(
            state = list,
            modifier = Modifier.weight(1f).fillMaxWidth(),
            contentPadding = PaddingValues(bottom = pageEdgeClearance),
        ) {
            if (history.isEmpty()) item { Label("暂无导入记录") }
            items(history, key = { it.id }) { item ->
                val shape = SquircleShape(COUIRoundCorner.M)
                Column(
                    Modifier.fillMaxWidth().padding(vertical = 5.dp)
                        .clip(shape)
                        .background(COUITheme.colorScheme.container8, shape)
                        .clickable { onSelect(item) }.padding(14.dp),
                ) {
                    Text(statusLabel(item.status), style = COUITheme.textStyles.bodyM, color = COUITheme.colorScheme.labelPrimary)
                    Spacer(Modifier.height(6.dp))
                    Label(item.started.replace('T', ' ').take(19))
                    Label("${item.entries.size} 个文件  ·  ${allCopyModes[item.engine] ?: "CAM 标准复制"}")
                    PathText(item.root)
                }
            }
        }
    }
}

@Composable
fun SettingsPage(c: CamController) {
    val enabled = c.ready && !c.busy
    val s = c.settings
    ScrollColumn(Modifier.fillMaxSize()) {
        Panel(Modifier.fillMaxWidth()) {
            SectionTitle("外观与反馈")
            Spacer(Modifier.height(18.dp))
            Choice(
                "界面主题",
                listOf("system" to "跟随系统", "light" to "浅色", "dark" to "深色"),
                s.themeMode,
                enabled,
            ) { v -> c.updateSettings { it.copy(themeMode = v) } }
            ToggleRow("减少动画", "减少页面与侧边栏的切换动画。", c.reduceMotion) { c.motion(it) }
            ToggleRow("完成提示音", "仅在全部选中文件成功校验或确认一致后播放。", s.sound, enabled) { v ->
                c.updateSettings { it.copy(sound = v) }
            }
        }
        Panel(Modifier.fillMaxWidth()) {
            SectionTitle(availableCopyModes.getValue("dart"))
            Spacer(Modifier.height(12.dp))
            Label("内置 Rust 原生引擎保留来源文件，按顺序编号处理同名冲突，逐文件校验 SHA-256 并生成导入清单。")
        }
        Panel(Modifier.fillMaxWidth()) {
            SectionTitle("设备记忆", "使用存储卷序列号关联设备名称；网络共享不建立卷绑定。")
            Spacer(Modifier.height(15.dp))
            val bindings = s.bindings
            val drives = c.state.drives.filter { it.serial.isNotEmpty() && !it.network }
            val keys = (drives.map { it.serial } + bindings.keys).distinct()
            if (keys.isEmpty()) Label("尚未找到可记忆的存储设备。可以先手动填写设备名称。")
            keys.forEach { serial ->
                val drive = drives.firstOrNull { it.serial == serial }
                Row(Modifier.fillMaxWidth().padding(vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(drive?.let { "${it.path} ${it.label}" } ?: "未连接的设备", style = COUITheme.textStyles.bodyM, color = COUITheme.colorScheme.labelPrimary)
                        Label("序列号 $serial  ·  ${bindings[serial].orEmpty().ifEmpty { "未绑定" }}")
                    }
                    Action("绑定当前设备名", enabled && s.device.isNotBlank(), compact = true) {
                        c.updateSettings { it.copy(bindings = it.bindings + (serial to s.device)) }
                    }
                    if (serial in bindings) {
                        Spacer(Modifier.width(8.dp))
                        Action("解除", enabled, compact = true) {
                            c.updateSettings { it.copy(bindings = it.bindings - serial) }
                        }
                    }
                }
            }
        }
        Panel(Modifier.fillMaxWidth()) {
            SectionTitle("关于 CAM")
            Spacer(Modifier.height(12.dp))
            Text("CAM $camVersion", style = COUITheme.textStyles.bodyL, color = COUITheme.colorScheme.labelPrimary)
            Label("Tauri v2 · Compose WasmJs · COUI 2.1.0 · Rust 原生引擎")
            Label("界面字体：MiSans · 小米")
            Spacer(Modifier.height(10.dp))
            PathText("配置目录：${c.dataDirectory}")
            Spacer(Modifier.height(12.dp))
            Action("打开配置目录", c.dataDirectory.isNotEmpty()) { c.openDirectory(c.dataDirectory) }
            Spacer(Modifier.height(10.dp))
            Label("所有扫描、复制、校验、设置和导入记录均在本机处理。")
        }
    }
}
