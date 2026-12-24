package cam

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import io.github.suqi8.coui.kmp.basic.BasicComponent
import io.github.suqi8.coui.kmp.basic.Card
import io.github.suqi8.coui.kmp.basic.CardListGroup
import io.github.suqi8.coui.kmp.basic.Chip
import io.github.suqi8.coui.kmp.basic.Text
import io.github.suqi8.coui.kmp.preference.PreferenceCategory
import io.github.suqi8.coui.kmp.theme.COUITheme
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive

private data class ExampleSnapshot(
    val paths: List<String> = emptyList(),
    val previous: List<String> = emptyList(),
    val error: String? = null,
    val pending: Boolean = true,
    val sourceSettings: AppSettings? = null,
    val sourceMacOs: Boolean? = null,
)

private fun ExampleSnapshot.markPending(): ExampleSnapshot = copy(
    paths = emptyList(),
    previous = paths.takeIf { it.isNotEmpty() } ?: previous,
    error = null,
    pending = true,
)

@Composable
fun StructurePage(c: CamController) {
    val rules = c.settings.rules
    val enabled = c.ready && !c.busy && !c.closing
    val isMacOs = c.isMacOs
    var example by remember { mutableStateOf(ExampleSnapshot()) }
    var adding by remember { mutableStateOf(false) }

    LaunchedEffect(c.settings, c.ready, isMacOs) {
        if (!c.ready) {
            example = example.markPending()
            return@LaunchedEffect
        }
        val captured = c.settings
        example = example.markPending()
        delay(280)
        try {
            val relative = c.archiveExamples(captured)
            currentCoroutineContext().ensureActive()
            if (captured != c.settings) return@LaunchedEffect
            val rendered = relative.map { joinExamplePath(captured.destination, it, isMacOs) }
            val previous = example.previous
            example = ExampleSnapshot(
                paths = rendered,
                previous = previous,
                error = null,
                pending = false,
                sourceSettings = captured,
                sourceMacOs = isMacOs,
            )
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (error: Exception) {
            currentCoroutineContext().ensureActive()
            if (captured != c.settings) return@LaunchedEffect
            val previous = example.previous
            example = ExampleSnapshot(
                paths = emptyList(),
                previous = previous,
                error = error.message ?: "无法生成示例路径",
                pending = false,
                sourceSettings = captured,
                sourceMacOs = isMacOs,
            )
        }
    }

    val exampleUpdating = example.pending || !c.ready || example.sourceSettings != c.settings || example.sourceMacOs != isMacOs
    val exampleNames = example.paths.map(::fileNameOfExample)
    val defaultRules = ArchiveRules()
    val hasCustomRules = rules.copy(mode = defaultRules.mode) != defaultRules
    val customScheme = rules.mode !in setOf("organized", "original") || (rules.mode == "organized" && hasCustomRules)
    val canRestoreCustom = rules.mode == "original" && hasCustomRules
    val schemeOptions = buildList {
        if (customScheme || canRestoreCustom) {
            add("custom" to if (canRestoreCustom) "返回自定义（保留当前规则）" else "自定义")
        }
        add("organized" to "推荐归档")
        add("original" to "保留原卡目录结构")
    }
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.TopStart) {
        Column(
            Modifier.widthIn(max = 860.dp).fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(bottom = pageEdgeClearance),
        ) {
            PreferenceCategory(
                title = "归档方案",
                endWidget = { ArchiveHeaderStatus(c, enabled, rules, defaultRules) },
            )
            Card(Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(bottom = 16.dp)) {
                CardListGroup {
                    if (c.settingsSaveError != null) {
                        item(key = "save-error") {
                            Box(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 10.dp)) {
                                Label("保存失败：${c.settingsSaveError}", color = LocalCamColors.current.danger)
                            }
                        }
                    }
                    item(key = "scheme") {
                        Choice(
                            "目录方案",
                            schemeOptions,
                            if (customScheme) "custom" else rules.mode,
                            enabled,
                        ) { mode ->
                            when (mode) {
                                "organized" -> if (rules != defaultRules) c.updateRules { ArchiveRules() }
                                "original" -> if (rules.mode != "original") c.updateRules { it.copy(mode = "original") }
                                "custom" -> if (rules.mode != "organized") c.updateRules { it.copy(mode = "organized") }
                                else -> Unit
                            }
                        }
                    }
                    if (rules.mode != "original") {
                        val selected = rules.layers
                        selected.forEachIndexed { index, key ->
                            item(key = "layer-$key") {
                                BasicComponent(
                                    title = layers[key] ?: key,
                                    startAction = {
                                        Text(
                                            "${index + 1}",
                                            style = COUITheme.textStyles.bodyS,
                                            color = LocalCamColors.current.muted,
                                        )
                                    },
                                    endActions = {
                                        Row(verticalAlignment = Alignment.CenterVertically) {
                                            LayerAction("上移", enabled = enabled && index > 0) {
                                                swapLayers(c, selected, index, index - 1)
                                            }
                                            LayerAction("下移", enabled = enabled && index < selected.lastIndex) {
                                                swapLayers(c, selected, index, index + 1)
                                            }
                                            LayerAction("移除", enabled = enabled) {
                                                c.updateRules { it.copy(layers = selected - key) }
                                            }
                                        }
                                    },
                                )
                            }
                        }
                        val missing = layers.keys.filterNot { it in selected }
                        item(key = "add-layer") {
                            BasicComponent(
                                title = "添加层级",
                                summary = when {
                                    missing.isEmpty() -> "所有层级均已添加"
                                    adding -> "选择要添加到末尾的层级"
                                    else -> "还有 ${missing.size} 个可选层级未添加"
                                },
                                enabled = enabled && missing.isNotEmpty(),
                                onClick = if (enabled && missing.isNotEmpty()) ({ adding = !adding }) else null,
                                endActions = if (missing.isEmpty()) {
                                    null
                                } else {
                                    {
                                        Text(
                                            if (adding) "收起" else "添加",
                                            style = COUITheme.textStyles.bodyXS,
                                            color = if (enabled) LocalCamColors.current.accent else LocalCamColors.current.muted,
                                        )
                                    }
                                },
                            )
                        }
                        if (adding && missing.isNotEmpty()) {
                            missing.forEach { key ->
                                item(key = "add-option-$key") {
                                    BasicComponent(
                                        title = layers[key] ?: key,
                                        enabled = enabled,
                                        onClick = if (enabled) ({
                                            c.updateRules { it.copy(layers = selected + key) }
                                            adding = false
                                        }) else null,
                                        endActions = {
                                            Text(
                                                "添加",
                                                style = COUITheme.textStyles.bodyXS,
                                                color = if (enabled) LocalCamColors.current.accent else LocalCamColors.current.muted,
                                            )
                                        },
                                    )
                                }
                            }
                        }
                    } else {
                        item(key = "original-chain") {
                            val chain = listOf(
                                "目标素材库",
                                layers.getValue("project"),
                                layers.getValue("device"),
                                "来源相对目录",
                                "文件名",
                            ).joinToString(" / ")
                            BasicComponent(
                                title = "保留原卡目录结构",
                                summary = "路径结构：$chain（不套用文件格式目录）。文件命名模板仍可单独设置。",
                            )
                        }
                    }
                    item(key = "preserve-sequences") {
                        ToggleRow(
                            "保留 DJI 全景与延时序列",
                            "识别路径中的 PANORAMA / HYPERLAPSE 后，整组保留原始文件名、连号与相对目录，不按日期、格式或命名模板拆组；目标、项目、相机前缀仍保留。",
                            rules.preserveSequences,
                            enabled,
                        ) { v -> c.updateRules { it.copy(preserveSequences = v) } }
                    }
                    if (rules.mode != "original") {
                        item(key = "separate-photos") {
                            ToggleRow(
                                "按照片格式分类",
                                "照片按扩展名分目录；关闭后统一放入 PHOTO。",
                                rules.separatePhotos,
                                enabled,
                            ) { v -> c.updateRules { it.copy(separatePhotos = v) } }
                        }
                        item(key = "separate-sidecars") {
                            ToggleRow(
                                "附属文件单独存放",
                                "XML、SRT、XMP 按扩展名存放；LRF、LRV 均归代理视频，单独存放时 LRF 归 LRF、LRV 归 PROXY；关闭后附属文件归 OTHER、代理视频归 VIDEO。",
                                rules.separateSidecars,
                                enabled,
                            ) { v -> c.updateRules { it.copy(separateSidecars = v) } }
                        }
                        item(key = "flatten-proxies") {
                            ToggleRow(
                                "LRF / LRV 统一放入 PROXY",
                                "仅推荐归档模式生效：LRF、LRV 集中放入 目标素材库/项目/相机/PROXY，覆盖通常分类；扩展名、LRF 重命名与同名策略保持不变。",
                                rules.flattenProxies,
                                enabled,
                            ) { v -> c.updateRules { it.copy(flattenProxies = v) } }
                        }
                    }
                    item(key = "rename-lrf") {
                        ToggleRow(
                            "将 LRF 扩展名改为 .mp4",
                            "仅重命名 LRF，不转码；扩展名改为 .mp4，{original} 使用 <原名>_LRF，LRV 不受影响。",
                            rules.renameLrf,
                            enabled,
                        ) { v -> c.updateRules { it.copy(renameLrf = v) } }
                    }
                }
            }
            PreferenceCategory(title = "文件命名")
            Card(
                Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(bottom = 16.dp),
                insideMargin = PaddingValues(16.dp),
            ) {
                Label("点击可用字段插入模板；扩展名由 CAM 保留，无效路径字符替换为下划线。")
                Spacer(Modifier.height(12.dp))
                Field(
                    label = "命名模板",
                    value = rules.filename,
                    enabled = enabled,
                    placeholder = "留空时保留原文件名",
                ) { v -> c.updateRules { it.copy(filename = v) } }
                val exampleError = example.error
                when {
                    exampleUpdating -> {
                        Spacer(Modifier.height(6.dp))
                        Label("正在更新示例文件名…")
                    }
                    exampleError != null -> {
                        Spacer(Modifier.height(6.dp))
                        Label(exampleError, color = LocalCamColors.current.danger)
                    }
                    exampleNames.isNotEmpty() -> {
                        Spacer(Modifier.height(6.dp))
                        Label("示例文件名：${exampleNames.joinToString("、")}")
                    }
                }
                Spacer(Modifier.height(12.dp))
                Label("可用字段")
                Spacer(Modifier.height(8.dp))
                FlowRow(
                    Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    listOf("date", "time", "device", "model", "original").forEach { key ->
                        Chip(
                            selected = false,
                            onClick = { c.updateRules { it.copy(filename = it.filename + "{$key}") } },
                            label = "{$key}",
                            enabled = enabled,
                        )
                    }
                }
                Spacer(Modifier.height(10.dp))
                Label("{model} 优先用素材记录的相机型号，缺失时用当前相机名称；{device} 用当前相机名称。")
            }
            PreferenceCategory(title = "同名文件处理")
            Card(
                Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(bottom = 16.dp),
                insideMargin = PaddingValues(16.dp),
            ) {
                Label("不静默覆盖，逐文件核对目标文件内容。")
                Spacer(Modifier.height(12.dp))
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    SameNameCase(
                        "1",
                        "同批同名文件",
                        "计划阶段按出现顺序从 _2 开始分配序号。",
                        "IMG_0001.ARW → IMG_0001.ARW、IMG_0001_2.ARW、IMG_0001_3.ARW",
                    )
                    SameNameCase(
                        "2",
                        "目标已有同名且内容一致",
                        "跳过复制，记为「一致，已跳过」并计入已校验；编号文件内容相同同样跳过。",
                        "已有 IMG_0001.ARW 一致 → 跳过；IMG_0001_2.ARW 一致 → 同样跳过",
                    )
                    SameNameCase(
                        "3",
                        "目标已有同名但内容不一致",
                        "保留已有文件，按序号另存；编号文件逐项比对，内容相同仍跳过，所有已检查候选均不同才继续取号。",
                        "所有已检查候选（IMG_0001.ARW、IMG_0001_2.ARW）均被占用且内容与源不同，IMG_0001_3.ARW 可用 → 另存 IMG_0001_3.ARW",
                    )
                }
            }
            if (c.plan != null || c.operation == "plan") {
                PreviewPanel(c, page = 1)
            } else {
                ExamplePathPanel(example, exampleUpdating)
            }
        }
    }
}

@Composable
private fun ArchiveHeaderStatus(c: CamController, enabled: Boolean, rules: ArchiveRules, defaultRules: ArchiveRules) {
    val p = LocalCamColors.current
    val (status, color) = when {
        !c.ready -> "连接中…" to p.muted
        c.settingsSaveError != null -> "保存失败" to p.danger
        c.settingsDirty -> "保存中…" to p.muted
        else -> "已保存" to p.success
    }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(2.dp)) {
        Text(status, style = COUITheme.textStyles.bodyXS, color = color)
        if (c.settingsSaveError != null) {
            TextAction("重试", enabled = c.ready && !c.busy && !c.submitting && !c.closing) { c.retryPreview() }
        }
        TextAction("恢复默认", enabled = enabled && rules != defaultRules) {
            c.updateRules { ArchiveRules() }
        }
    }
}

@Composable
private fun TextAction(text: String, enabled: Boolean, onClick: () -> Unit) {
    val p = LocalCamColors.current
    Text(
        text,
        style = COUITheme.textStyles.bodyXS,
        color = if (enabled) p.accent else p.muted,
        modifier = Modifier.clip(camShapeSmall)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(horizontal = 8.dp, vertical = 4.dp),
    )
}

@Composable
private fun LayerAction(text: String, enabled: Boolean, onClick: () -> Unit) {
    val p = LocalCamColors.current
    Text(
        text,
        style = COUITheme.textStyles.bodyXS,
        color = if (enabled) p.accent else p.muted,
        modifier = Modifier.clip(camShapeSmall)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(horizontal = 7.dp, vertical = 6.dp),
    )
}

@Composable
private fun SameNameCase(index: String, title: String, detail: String, sample: String) {
    val scheme = COUITheme.colorScheme
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.Top) {
        Text(
            index,
            style = COUITheme.textStyles.bodyS,
            color = LocalCamColors.current.muted,
            modifier = Modifier.width(20.dp),
        )
        Column(Modifier.weight(1f)) {
            Text(title, style = COUITheme.textStyles.bodyM, color = scheme.labelPrimary)
            Spacer(Modifier.height(2.dp))
            Label(detail)
            Spacer(Modifier.height(2.dp))
            Label(sample)
        }
    }
}

@Composable
private fun ExamplePathPanel(example: ExampleSnapshot, updating: Boolean) {
    val p = LocalCamColors.current
    PreferenceCategory(title = "示例路径")
    Card(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(bottom = 16.dp),
        insideMargin = PaddingValues(16.dp),
    ) {
        Label("按一张 ARW、一段 MP4、一个 XML 示例生成；变更部分高亮。")
        Spacer(Modifier.height(10.dp))
        when {
            updating -> Label("正在更新示例路径…")
            example.error != null -> Label("无法生成示例路径：${example.error}", color = p.danger)
            example.paths.isEmpty() -> Label("暂无示例路径。")
            else -> {
                var hasHighlight = false
                val removed = linkedSetOf<String>()
                example.paths.forEachIndexed { index, path ->
                    val old = example.previous.getOrNull(index)
                    val segments = splitPathSegments(path)
                    val oldTexts = old?.let { splitPathSegments(it).map { segment -> segment.text } }.orEmpty()
                    val change = if (old == null) PathChange() else pathChange(oldTexts, segments.map { it.text })
                    val changed = change.changed
                    if (changed.isNotEmpty()) hasHighlight = true
                    removed.addAll(change.removed)
                    val annotated = buildAnnotatedString {
                        segments.forEachIndexed { segmentIndex, segment ->
                            append(segment.prefix)
                            if (segmentIndex in changed) {
                                withStyle(SpanStyle(color = p.accent, background = p.selected)) {
                                    append(segment.text)
                                }
                            } else {
                                append(segment.text)
                            }
                        }
                    }
                    if (index > 0) Spacer(Modifier.height(6.dp))
                    Text(
                        annotated,
                        style = COUITheme.textStyles.bodyXS,
                        color = COUITheme.colorScheme.labelPrimary,
                    )
                }
                if (removed.isNotEmpty()) {
                    Spacer(Modifier.height(8.dp))
                    Label("已移除：${removed.joinToString("、")}")
                }
                if (hasHighlight) {
                    Spacer(Modifier.height(8.dp))
                    Label("高亮为本次设置变更影响的部分。")
                }
            }
        }
    }
}

private data class PathSegment(val prefix: String, val text: String)

private fun joinExamplePath(destination: String, relative: String, isMacOs: Boolean): String {
    val root = destination.trim().ifEmpty { "目标素材库（未填写）" }
    val relativeClean = relative.trim().trimStart('\\', '/')
    val separator = when {
        root.contains('\\') -> "\\"
        root.contains('/') -> "/"
        isMacOs -> "/"
        else -> "\\"
    }
    val rootClean = root.trimEnd('\\', '/')
    return if (rootClean.isEmpty()) "$separator$relativeClean" else "$rootClean$separator$relativeClean"
}

private fun fileNameOfExample(path: String): String =
    path.substringAfterLast('\\').substringAfterLast('/')

private fun swapLayers(c: CamController, selected: List<String>, from: Int, to: Int) {
    if (from !in selected.indices || to !in selected.indices) return
    val next = selected.toMutableList()
    val previous = next[from]
    next[from] = next[to]
    next[to] = previous
    c.updateRules { it.copy(layers = next) }
}

private fun splitPathSegments(path: String): List<PathSegment> {
    val result = mutableListOf<PathSegment>()
    val prefix = StringBuilder()
    val text = StringBuilder()
    for (ch in path) {
        if (ch == '/' || ch == '\\') {
            if (text.isNotEmpty()) {
                result.add(PathSegment(prefix.toString(), text.toString()))
                prefix.clear()
                text.clear()
            }
            prefix.append(ch)
        } else {
            text.append(ch)
        }
    }
    if (text.isNotEmpty() || prefix.isNotEmpty()) {
        result.add(PathSegment(prefix.toString(), text.toString()))
    }
    return result
}

private data class PathChange(val changed: Set<Int> = emptySet(), val removed: List<String> = emptyList())

private fun pathChange(old: List<String>, current: List<String>): PathChange {
    if (old == current) return PathChange()
    val shared = minOf(old.size, current.size)
    var prefix = 0
    while (prefix < shared && old[prefix] == current[prefix]) prefix++
    var suffix = 0
    while (suffix < shared - prefix && old[old.lastIndex - suffix] == current[current.lastIndex - suffix]) suffix++
    val start = prefix
    val end = current.size - suffix
    val changed = if (start < end) (start until end).toSet() else emptySet()
    if (changed.isNotEmpty()) return PathChange(changed = changed)
    val oldStart = prefix
    val oldEnd = old.size - suffix
    val removed = if (oldStart < oldEnd) old.subList(oldStart, oldEnd).filter { it.isNotBlank() } else emptyList()
    return PathChange(removed = removed)
}
