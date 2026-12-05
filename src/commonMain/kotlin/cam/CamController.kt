package cam

import androidx.compose.runtime.*
import kotlinx.coroutines.*
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString

@Serializable
private data class ScanReq(val source: String)

@Serializable
private data class SelectReq(val ids: List<String>, val checked: Boolean)

@Serializable
private data class SettingsReq(val settings: AppSettings)

@Serializable
private data class ImportReq(val planId: String)

class CamController(
    private val scope: CoroutineScope,
    private val bridge: PlatformBridge,
) {
    var state by mutableStateOf(EngineState()); private set
    var activity by mutableStateOf<TransferActivity?>(null); private set
    var settings by mutableStateOf(AppSettings()); private set
    var ready by mutableStateOf(false); private set
    var notice by mutableStateOf<String?>(null)
    var page by mutableIntStateOf(0)
    var settingsDirty by mutableStateOf(false); private set
    var closing by mutableStateOf(false); private set
    var confirmClose by mutableStateOf(false)
    var reduceMotion by mutableStateOf(bridge.getPreference("reduceMotion", false)); private set

    private var revision = 0
    private var debounce: Job? = null
    private val actions = Mutex()
    private var loaded = false
    private var sawImport = false

    val isMacOs get() = bridge.isMacOs || state.os.equals("macos", ignoreCase = true)
    val operation get() = state.operation
    val busy get() = operation.isNotEmpty()
    val transferring get() = operation == "import"
    val plan get() = state.plan
    val report get() = state.report
    val readiness get() = importReadiness(state, settings, ready, settingsDirty, closing)
    val canStart get() = readiness.canImport
    val error get() = notice ?: state.error?.ifEmpty { null }
    val dataDirectory get() = state.dataDirectory

    fun start() {
        bridge.listen("cam://state") { payload ->
            scope.launch {
                runCatching { camJson.decodeFromString<EngineState>(payload) }
                    .onSuccess(::applyState)
                    .onFailure { notice = "状态解析失败：${it.message}" }
            }
        }
        bridge.listen("cam://activity") { payload ->
            scope.launch {
                runCatching { camJson.decodeFromString<TransferActivity>(payload) }
                    .onSuccess { activity = it }
            }
        }
        bridge.listen("cam://close-requested") {
            scope.launch {
                if (busy) confirmClose = true else closeApp()
            }
        }
        scope.launch {
            if (!bridge.isTauri) {
                notice = "当前运行在浏览器预览模式，请通过 Tauri 桌面程序启动。"
                return@launch
            }
            runCatching {
                val raw = bridge.invoke("cam_initialize")
                applyState(camJson.decodeFromString<EngineState>(raw))
            }.onFailure { notice = it.message ?: "连接本地传输引擎失败" }
        }
    }

    private fun applyState(next: EngineState) {
        state = next
        if (!loaded) {
            settings = next.settings
            loaded = true
        }
        ready = true
        if (next.operation == "scan" || next.operation == "plan") activity = null
        if (next.operation == "import") sawImport = true
        if (sawImport && next.operation.isEmpty()) {
            sawImport = false
            if (next.report?.status == "completed" && settings.sound) {
                runCatching { bridge.beep() }
            }
        }
        if (!settingsDirty && next.operation.isEmpty()) {
            settings = next.settings
        }
    }

    fun updateSettings(transform: (AppSettings) -> AppSettings) {
        if (transferring || operation == "scan" || closing) return
        settings = transform(settings)
        revision++
        settingsDirty = true
        debounce?.cancel()
        debounce = scope.launch {
            delay(450)
            enqueue { flushSettings() }
        }
    }

    fun updateRules(transform: (ArchiveRules) -> ArchiveRules) =
        updateSettings { it.copy(rules = transform(it.rules)) }

    private suspend fun flushSettings() {
        if (!settingsDirty) return
        val savedRevision = revision
        val raw = bridge.invoke("cam_settings", camJson.encodeToString(SettingsReq(settings)))
        if (raw.isNotBlank()) applyState(camJson.decodeFromString(raw))
        if (savedRevision == revision) settingsDirty = false
    }

    private fun enqueue(action: suspend () -> Unit) {
        scope.launch {
            actions.withLock {
                runCatching { action() }.onFailure { notice = it.message ?: it.toString() }
            }
        }
    }

    fun scan(source: String) {
        if (!ready || busy || closing) return
        notice = null
        enqueue {
            flushSettings()
            bridge.invoke("cam_scan", camJson.encodeToString(ScanReq(source)))
        }
    }

    fun select(ids: List<String>, checked: Boolean) {
        if (busy || !ready) return
        enqueue {
            flushSettings()
            val raw = bridge.invoke("cam_select", camJson.encodeToString(SelectReq(ids, checked)))
            if (raw.isNotBlank()) applyState(camJson.decodeFromString(raw))
        }
    }

    fun importFiles() {
        if (!canStart || closing) return
        notice = null
        enqueue {
            flushSettings()
            val id = plan?.id?.ifEmpty { null } ?: error("请先生成目录预览")
            bridge.invoke("cam_import", camJson.encodeToString(ImportReq(id)))
        }
    }

    fun retry() {
        if (busy || !ready || settingsDirty) return
        notice = null
        enqueue { bridge.invoke("cam_retry") }
    }

    fun cancel() {
        scope.launch {
            runCatching { bridge.invoke("cam_cancel") }.onFailure { notice = it.message }
        }
    }

    fun refreshDrives() = enqueue {
        val raw = bridge.invoke("cam_refresh_drives")
        if (raw.isNotBlank()) applyState(camJson.decodeFromString(raw))
    }

    fun clearError() {
        notice = null
        scope.launch { runCatching { bridge.invoke("cam_clear_error") } }
    }

    fun motion(reduce: Boolean) {
        reduceMotion = reduce
        bridge.setPreference("reduceMotion", reduce)
    }

    fun chooseDirectory(onSelected: (String) -> Unit) {
        scope.launch {
            runCatching { bridge.chooseDirectory("选择本地文件夹或网络位置") }
                .onSuccess { path -> if (!path.isNullOrBlank()) onSelected(path) }
                .onFailure { notice = it.message }
        }
    }

    fun chooseFastCopy() {
        scope.launch {
            runCatching { bridge.chooseFile("选择 FastCopy.exe", "Windows 程序", listOf("exe")) }
                .onSuccess { path -> if (!path.isNullOrBlank()) updateSettings { it.copy(externalFastCopyPath = path) } }
                .onFailure { notice = it.message }
        }
    }

    fun openDirectory(path: String) {
        scope.launch {
            runCatching { bridge.openDirectory(path) }.onFailure { notice = it.message }
        }
    }

    fun logText(): String = buildString {
        appendLine(state.logs.joinToString("\r\n"))
        report?.let { current ->
            current.entries.forEach {
                appendLine("${statusLabel(it.status)}\t${it.source}\t${it.destination}\t${it.sha256}\t${it.error}")
            }
            appendLine("导入清单：${current.manifestPath}")
        }
    }

    fun copyLogs() {
        scope.launch {
            runCatching { bridge.copyToClipboard(logText()) }
                .onSuccess { notice = "日志已复制到剪贴板" }
                .onFailure { notice = it.message }
        }
    }

    fun exportLogs() {
        scope.launch {
            runCatching {
                val saved = bridge.saveTextFile("导出传输日志", "CAM-logs.txt", logText())
                if (!saved.isNullOrBlank()) notice = "日志已导出：$saved"
            }.onFailure { notice = it.message }
        }
    }

    fun syncWindowTheme(dark: Boolean) {
        scope.launch { runCatching { bridge.applyWindowTheme(dark) } }
    }

    fun closeApp() {
        if (closing) return
        closing = true
        confirmClose = false
        debounce?.cancel()
        scope.launch {
            runCatching {
                if (busy) bridge.invoke("cam_cancel")
                if (settingsDirty) flushSettings()
                bridge.invoke("cam_shutdown")
            }
            bridge.closeWindow()
        }
    }
}
