package cam

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import io.github.suqi8.coui.kmp.basic.BasicComponent
import io.github.suqi8.coui.kmp.basic.Card
import io.github.suqi8.coui.kmp.basic.CardListGroup
import io.github.suqi8.coui.kmp.basic.Text
import io.github.suqi8.coui.kmp.preference.PreferenceCategory
import io.github.suqi8.coui.kmp.theme.COUITheme

@Composable
fun SettingsPage(c: CamController) {
    val enabled = c.ready && !c.busy && !c.closing
    val s = c.settings
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.TopStart) {
        Column(
            Modifier.widthIn(max = 860.dp).fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(bottom = pageEdgeClearance),
        ) {
            PreferenceCategory(title = "外观与反馈")
            Card(Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(bottom = 16.dp)) {
                CardListGroup {
                    item(key = "theme") {
                        Choice(
                            "界面主题",
                            listOf("system" to "跟随系统", "light" to "浅色", "dark" to "深色"),
                            s.themeMode,
                            enabled,
                        ) { v -> c.updateSettings { it.copy(themeMode = v) } }
                    }
                    item(key = "reduce-motion") {
                        ToggleRow("减少动画", "减少页面与底部导航的切换动画。", c.reduceMotion) { c.motion(it) }
                    }
                    item(key = "sound") {
                        ToggleRow(
                            "结束提示音",
                            "全部选中文件成功校验或确认一致时播放成功提示音；导入失败或取消时播放不同的异常提示音。",
                            s.sound,
                            enabled,
                        ) { v -> c.updateSettings { it.copy(sound = v) } }
                    }
                }
            }
            PreferenceCategory(title = "存储卡")
            Card(Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(bottom = 16.dp)) {
                CardListGroup {
                    item(key = "watch-cards") {
                        ToggleRow(
                            "插入存储卡时唤起窗口",
                            "CAM 运行时插入可移动盘会唤起窗口并提示，不自动导入。",
                            s.watchCards,
                            enabled,
                        ) { v -> c.updateSettings { it.copy(watchCards = v) } }
                    }
                }
            }
            BindingPanel(c, enabled, s)
            PreferenceCategory(title = "关于 CAM")
            Card(Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(bottom = 16.dp)) {
                CardListGroup {
                    item(key = "version") {
                        BasicComponent(
                            title = "CAM $camVersion",
                            summary = "Tauri v2 · Compose WasmJs · COUI 2.1.0 · Rust 原生引擎\n界面字体：MiSans · 小米",
                        )
                    }
                    item(key = "local") {
                        BasicComponent(
                            title = "本地处理",
                            summary = "保留来源文件，同名文件自动编号，逐文件校验 SHA-256，并生成导入清单。所有扫描、复制、校验、设置和导入记录均在本机处理。",
                        )
                    }
                    item(key = "config") {
                        BasicComponent(
                            title = "配置目录",
                            summary = c.dataDirectory.ifBlank { "未记录" },
                            endActions = {
                                Action("打开配置目录", enabled = c.dataDirectory.isNotEmpty(), compact = true) {
                                    c.openDirectory(c.dataDirectory)
                                }
                            },
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun BindingPanel(c: CamController, enabled: Boolean, s: AppSettings) {
    val bindings = s.bindings
    val drives = c.state.drives
    val driveBySerial = remember(drives) {
        drives.filter { it.serial.isNotEmpty() && !it.network }.associateBy { it.serial }
    }
    val primarySerials = remember(drives, bindings) {
        val movable = drives.filter { it.serial.isNotEmpty() && !it.network && it.removable }.map { it.serial }
        val online = drives.filter { it.serial.isNotEmpty() && !it.network }.map { it.serial }.toSet()
        val offlineBound = bindings.keys.filterNot { it in online }
        (movable + offlineBound).distinct()
    }
    val otherSerials = remember(drives) {
        drives.filter { it.serial.isNotEmpty() && !it.network && !it.removable }
            .map { it.serial }.distinct()
    }
    var showOther by remember { mutableStateOf(false) }
    PreferenceCategory(title = "存储卡绑定相机")
    Card(Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(bottom = 16.dp)) {
        Box(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 4.dp)) {
            Label("使用存储卡序列号绑定相机名称；扫描时识别出的相机名称仅填入空白的相机名称，手动绑定优先，不覆盖已填写内容。网络共享不建立卷绑定。")
        }
        CardListGroup {
            if (primarySerials.isEmpty() && otherSerials.isEmpty()) {
                item(key = "binding-empty") {
                    BasicComponent(
                        title = "尚未发现可绑定的存储卡",
                        summary = "插入存储卡后在素材导入页刷新，或先在素材导入页填写相机名称。",
                    )
                }
            } else {
                if (primarySerials.isEmpty()) {
                    item(key = "binding-none") {
                        BasicComponent(title = "尚未发现可移动存储卡或已绑定记录")
                    }
                }
                primarySerials.forEach { serial ->
                    item(key = "binding-$serial") {
                        BindingRow(c, serial, driveBySerial[serial], bindings[serial], s.device.trim(), enabled)
                    }
                }
                if (otherSerials.isNotEmpty()) {
                    item(key = "other-drives") {
                        BasicComponent(
                            title = if (showOther) "收起其他磁盘（${otherSerials.size}）" else "其他磁盘（${otherSerials.size}）",
                            summary = if (showOther) null else "内置磁盘默认折叠。",
                            onClick = { showOther = !showOther },
                            endActions = {
                                Text(
                                    if (showOther) "收起" else "展开",
                                    style = COUITheme.textStyles.bodyXS,
                                    color = LocalCamColors.current.accent,
                                )
                            },
                        )
                    }
                    if (showOther) {
                        otherSerials.forEach { serial ->
                            item(key = "other-$serial") {
                                BindingRow(c, serial, driveBySerial[serial], bindings[serial], s.device.trim(), enabled)
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun BindingRow(
    c: CamController,
    serial: String,
    drive: DriveInfo?,
    bound: String?,
    deviceName: String,
    enabled: Boolean,
) {
    val title = drive?.let { listOf(it.path, it.label).filter(String::isNotBlank).joinToString(" ") } ?: "未连接的存储卡"
    BasicComponent(
        title = title,
        summary = "序列号 $serial · ${if (bound.isNullOrBlank()) "未绑定" else "已绑定 $bound"}",
        endActions = {
            if (bound.isNullOrBlank()) {
                Action(
                    if (deviceName.isNotBlank()) "绑定为 $deviceName" else "绑定当前相机名称",
                    enabled = enabled && deviceName.isNotBlank(),
                    compact = true,
                ) {
                    c.updateSettings { it.copy(bindings = it.bindings + (serial to deviceName)) }
                }
            } else {
                Action("解除绑定", enabled = enabled, compact = true) {
                    c.updateSettings { it.copy(bindings = it.bindings - serial) }
                }
            }
        },
    )
}


