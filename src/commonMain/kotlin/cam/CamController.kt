package cam

import androidx.compose.runtime.*
import androidx.compose.runtime.snapshots.Snapshot
import kotlinx.coroutines.*
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.collectLatest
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

@Serializable
private data class HistoryReq(val id: String)

@Serializable
private data class DestinationSpaceReq(val path: String)

@Serializable
private data class BackupReq(val id: String, val destination: String)

@Serializable
private data class ExportReportsReq(val id: String)

@Serializable
private data class DestinationSpaceResp(val freeBytes: Long? = null)

internal data class DestinationSpaceKey(
    val path: String,
    val ready: Boolean,
    val sequence: Long,
    val planId: String?,
    val settingsDirty: Boolean,
    val selectionPending: Boolean,
) {
    fun sameTarget(other: DestinationSpaceKey): Boolean =
        path == other.path &&
            ready == other.ready &&
            planId == other.planId &&
            settingsDirty == other.settingsDirty &&
            selectionPending == other.selectionPending
}

private data class DestinationSpaceRequest(
    val key: DestinationSpaceKey,
    val planHasSpace: Boolean,
)

internal data class DestinationSpaceProbe(
    val key: DestinationSpaceKey,
    val state: DestinationSpaceState,
)

internal fun destinationSpaceState(
    planFreeBytes: Long?,
    key: DestinationSpaceKey,
    probe: DestinationSpaceProbe?,
): DestinationSpaceState {
    if (planFreeBytes != null) return DestinationSpaceState(freeBytes = planFreeBytes)
    val matched = probe?.takeIf { it.key.sameTarget(key) }
    return when {
        matched != null -> matched.state
        key.path.isEmpty() -> DestinationSpaceState()
        else -> DestinationSpaceState(probing = true)
    }
}

internal fun destinationSpaceProbingProbe(
    previous: DestinationSpaceProbe?,
    key: DestinationSpaceKey,
): DestinationSpaceProbe {
    val retained = previous?.takeIf { it.key.sameTarget(key) }?.state?.copy(probing = true)
    return DestinationSpaceProbe(key, retained ?: DestinationSpaceState(probing = true))
}

internal fun destinationSpaceResultApplies(
    currentKey: DestinationSpaceKey,
    requestKey: DestinationSpaceKey,
    planFreeBytes: Long?,
): Boolean = currentKey == requestKey && planFreeBytes == null

internal const val CARD_POLL_INTERVAL_MS = 2000L

internal data class CardWatchStep(
    val baseline: Boolean,
    val arrivals: List<DriveInfo>,
    val removed: List<DriveInfo>,
    val cards: List<DriveInfo>,
) {
    val changed: Boolean get() = arrivals.isNotEmpty() || removed.isNotEmpty()
}

internal fun cardIdentity(drive: DriveInfo): String =
    "${drive.path.trim().uppercase()}|${drive.serial.trim()}"

internal fun watchableCards(drives: List<DriveInfo>): List<DriveInfo> {
    val seen = mutableSetOf<String>()
    return drives.filter { drive ->
        drive.removable && !drive.network && drive.path.isNotBlank() && seen.add(cardIdentity(drive))
    }
}

internal fun cardWatchStep(previous: List<DriveInfo>?, observed: List<DriveInfo>): CardWatchStep {
    val cards = watchableCards(observed)
    if (previous == null) return CardWatchStep(baseline = true, emptyList(), emptyList(), cards)
    val prior = watchableCards(previous)
    val priorKeys = prior.mapTo(mutableSetOf(), ::cardIdentity)
    val currentKeys = cards.mapTo(mutableSetOf(), ::cardIdentity)
    return CardWatchStep(
        baseline = false,
        arrivals = cards.filter { cardIdentity(it) !in priorKeys },
        removed = prior.filter { cardIdentity(it) !in currentKeys },
        cards = cards,
    )
}

internal fun cardArrivalNotice(arrivals: List<DriveInfo>): String {
    val names = arrivals.joinToString("、") { drive ->
        val label = drive.label.trim()
        val path = drive.path.trim()
        if (label.isEmpty()) path else "$label（$path）"
    }
    return "检测到新插入的存储卡：$names。请在界面中手动选择该来源并开始扫描；不会自动读取或写入存储卡。"
}

internal fun importCompleted(previousOperation: String, nextOperation: String): Boolean =
    previousOperation == "import" && nextOperation.isEmpty()

internal fun backgroundStartAllowed(active: String?, ready: Boolean, busy: Boolean, closing: Boolean): Boolean =
    active == null && ready && !busy && !closing

internal fun errorClearAllowed(active: String?): Boolean = active == null

internal fun pendingCancelFor(pendingId: Long?, operation: String, operationId: Long): Long? =
    pendingId?.takeIf { operation.isNotEmpty() && it == operationId }

internal fun commandNotice(raw: String, fallback: String): String =
    raw.trim().ifEmpty { fallback }

class CamController(
    private val scope: CoroutineScope,
    private val bridge: PlatformBridge,
) {
    var state by mutableStateOf(EngineState()); private set
    var activity by mutableStateOf<TransferActivity?>(null); private set
    var settings by mutableStateOf(AppSettings()); private set
    var ready by mutableStateOf(false); private set
    var notice by mutableStateOf<String?>(null)
    private var commandError by mutableStateOf<String?>(null)
    var page by mutableIntStateOf(0)
        private set
    var previewDialog by mutableStateOf(false)
    private var choosingDirectory by mutableStateOf(false)
    var settingsDirty by mutableStateOf(false); private set
    var settingsSaveError by mutableStateOf<String?>(null); private set
    var savingManifestIds by mutableStateOf<Set<String>>(emptySet()); private set
    var manifestSaveErrors by mutableStateOf<Map<String, String>>(emptyMap()); private set
    var selectionSaveFailed by mutableStateOf(false); private set
    var closing by mutableStateOf(false); private set
    var confirmClose by mutableStateOf(false)
    var closeSaveError by mutableStateOf<String?>(null); private set
    var refreshingDrives by mutableStateOf(false); private set
    var backgroundOperation by mutableStateOf<String?>(null); private set
    var reduceMotion by mutableStateOf(bridge.getPreference("reduceMotion", false)); private set

    private var settingsRevision = 0
    private var selectionRevision = 0
    private var submission by mutableStateOf<SubmissionVersion?>(null)
    private var cancelPendingId by mutableStateOf<Long?>(null)
    private var settingsTimer: Job? = null
    private var selectionTimer: Job? = null
    private val actions = Mutex()
    private val pendingSelection = mutableStateMapOf<String, Boolean>()
    private var spaceProbe by mutableStateOf<DestinationSpaceProbe?>(null)
    private val savedSelection by derivedStateOf { state.selectedIds.toHashSet() }
    val selectedIds: Set<String> by derivedStateOf {
        if (pendingSelection.isEmpty()) savedSelection else savedSelection.toMutableSet().apply {
            pendingSelection.forEach { (id, checked) -> if (checked) add(id) else remove(id) }
        }
    }
    val isMacOs get() = bridge.isMacOs || state.os.equals("macos", ignoreCase = true)
    val operation get() = state.operation
    val busy get() = operation.isNotEmpty() || backgroundOperation != null
    val transferring get() = operation == "import"
    val plan get() = state.plan
    val report get() = state.report
    private val effectivePlan: ArchivePlan?
        get() = state.plan?.takeUnless { settingsDirty || selectionPending || operation == "scan" || operation == "plan" }

    private val destinationSpaceKey: DestinationSpaceKey
        get() = DestinationSpaceKey(
            path = settings.destination.trim(),
            ready = ready,
            sequence = state.sequence,
            planId = state.plan?.id,
            settingsDirty = settingsDirty,
            selectionPending = selectionPending,
        )

    val destinationSpace: DestinationSpaceState by derivedStateOf {
        destinationSpaceState(effectivePlan?.freeBytes, destinationSpaceKey, spaceProbe)
    }

    val readiness by derivedStateOf {
        importReadiness(
            state,
            settings,
            ready,
            settingsDirty,
            closing,
            destinationFreeBytes = destinationSpace.freeBytes,
        )
    }
    val submitting get() = submission != null
    val selectionPending get() = pendingSelection.isNotEmpty()
    val canStart get() = readiness.canImport && !selectionPending && !submitting
    val canRetry get() = ready && !busy && !closing && !settingsDirty && !selectionPending && !submitting &&
        report?.entries?.any { it.status == "failed" || it.status == "cancelled" } == true
    val error get() = commandError ?: settingsSaveError ?: state.error?.ifEmpty { null }
    val cancelRequested get() = state.cancelRequested || pendingCancelFor(cancelPendingId, operation, state.operationId) != null
    val dataDirectory get() = state.dataDirectory
    val canUseImportShortcuts get() = page == 0 && ready && !busy && !submitting && !closing &&
        !confirmClose && closeSaveError == null && !previewDialog && !choosingDirectory

    fun navigate(next: Int) {
        if (next != page) {
            previewDialog = false
            page = next
        }
    }

    suspend fun start() = coroutineScope {
        if (!bridge.isTauri) {
            notice = "当前运行在浏览器预览模式，请通过 Tauri 桌面程序启动。"
            return@coroutineScope
        }
        val unlisten = mutableListOf<() -> Unit>()
        val activities = Channel<String>(Channel.CONFLATED)
        try {
            unlisten += bridge.listen("cam://close-requested") {
                if (closeSaveError == null) {
                    if (busy) confirmClose = true else closeApp()
                }
            }
            unlisten += bridge.listen("cam://state") { payload ->
                runCatching { camJson.decodeFromString<EngineState>(payload) }
                    .onSuccess(::applyState)
                    .onFailure { commandError = "状态解析失败：${it.message}" }
            }
            unlisten += bridge.listen("cam://activity") { activities.trySend(it) }
            launch {
                for (payload in activities) {
                    delay(70)
                    val latest = activities.tryReceive().getOrNull() ?: payload
                    val next = runCatching { camJson.decodeFromString<TransferActivity>(latest) }.getOrNull()
                    currentActivity(state.operation, state.operationId, next)?.let { activity = it }
                }
            }
            applyState(camJson.decodeFromString(bridge.invoke("cam_initialize")))
            launch { observeDestinationSpace() }
            launch { observeCards() }
            awaitCancellation()
        } catch (failure: Exception) {
            if (failure is CancellationException) throw failure
            commandError = failure.message ?: "连接本地传输引擎失败"
            awaitCancellation()
        } finally {
            activities.close()
            unlisten.asReversed().forEach { it() }
        }
    }

    private suspend fun observeDestinationSpace() {
        snapshotFlow {
            DestinationSpaceRequest(
                key = destinationSpaceKey,
                planHasSpace = effectivePlan?.freeBytes != null,
            )
        }.collectLatest { request ->
            val key = request.key
            if (request.planHasSpace) {
                spaceProbe = null
                return@collectLatest
            }
            if (key.path.isEmpty()) {
                spaceProbe = DestinationSpaceProbe(key, DestinationSpaceState())
                return@collectLatest
            }
            if (!key.ready) {
                spaceProbe = DestinationSpaceProbe(key, DestinationSpaceState(probing = true))
                return@collectLatest
            }
            spaceProbe = destinationSpaceProbingProbe(spaceProbe, key)
            delay(300)
            try {
                val freeBytes = destinationFreeBytes(key.path)
                if (destinationSpaceResultApplies(destinationSpaceKey, key, effectivePlan?.freeBytes)) {
                    spaceProbe = DestinationSpaceProbe(key, DestinationSpaceState(freeBytes = freeBytes))
                }
            } catch (failure: Exception) {
                if (failure is CancellationException) throw failure
                if (destinationSpaceResultApplies(destinationSpaceKey, key, effectivePlan?.freeBytes)) {
                    spaceProbe = DestinationSpaceProbe(
                        key,
                        DestinationSpaceState(
                            error = failure.message?.takeIf { it.isNotBlank() } ?: "无法读取目标可用空间",
                        ),
                    )
                }
            }
        }
    }

    private fun applyState(next: EngineState) {
        if (next.sequence < state.sequence) return
        val previousOperation = state.operation
        if (state.operation != next.operation || state.operationId != next.operationId) activity = null
        if (submission?.operationId?.let { it != next.operationId } == true) submission = null
        state = next.copy(
            files = state.files.takeIf { it == next.files } ?: next.files,
            batches = state.batches.takeIf { it == next.batches } ?: next.batches,
            selectedIds = state.selectedIds.takeIf { it == next.selectedIds } ?: next.selectedIds,
            report = state.report?.takeIf { it == next.report } ?: next.report,
        )
        cancelPendingId = pendingCancelFor(cancelPendingId, next.operation, next.operationId)
        ready = true
        if (importCompleted(previousOperation, next.operation)) {
            val sound = completionSound(next.report?.status, next.error)
            if (sound != null && settings.sound) {
                runCatching { bridge.beep(sound) }
            }
        }
        if (!settingsDirty && next.operation.isEmpty()) {
            settings = next.settings
        }
    }

    private suspend fun observeCards() {
        snapshotFlow { settings.watchCards && ready && !closing }.collectLatest { watching ->
            if (!watching) return@collectLatest
            var baseline: List<DriveInfo>? = null
            while (true) {
                delay(CARD_POLL_INTERVAL_MS)
                val observed = try {
                    camJson.decodeFromString<List<DriveInfo>>(bridge.invoke("cam_poll_cards"))
                } catch (failure: CancellationException) {
                    throw failure
                } catch (_: Exception) {
                    continue
                }
                val step = cardWatchStep(baseline, observed)
                baseline = step.cards
                if (step.baseline) continue
                if (step.changed) refreshDrivesQuietly()
                if (step.arrivals.isNotEmpty() && !closing) {
                    try {
                        bridge.invoke("cam_show_window")
                    } catch (failure: CancellationException) {
                        throw failure
                    } catch (_: Exception) {
                    }
                    notice = cardArrivalNotice(step.arrivals)
                }
            }
        }
    }

    private suspend fun refreshDrivesQuietly() {
        try {
            val raw = bridge.invoke("cam_refresh_drives")
            if (raw.isNotBlank() && !closing) applyState(camJson.decodeFromString(raw))
        } catch (failure: CancellationException) {
            throw failure
        } catch (_: Exception) {
        }
    }

    fun updateSettings(transform: (AppSettings) -> AppSettings) {
        if (busy || submitting || closing) return
        settings = transform(settings)
        settingsRevision++
        settingsDirty = true
        settingsSaveError = null
        settingsTimer?.cancel()
        settingsTimer = scope.launch {
            delay(450)
            retryPreview()
        }
    }

    fun updateRules(transform: (ArchiveRules) -> ArchiveRules) =
        updateSettings { it.copy(rules = transform(it.rules)) }

    private suspend fun flushSettings(): Boolean {
        if (!settingsDirty) return true
        val savedRevision = settingsRevision
        val next = try {
            val raw = bridge.invoke("cam_settings", camJson.encodeToString(SettingsReq(settings)))
            camJson.decodeFromString<EngineState>(raw)
        } catch (failure: Exception) {
            if (failure is CancellationException) throw failure
            if (savedRevision == settingsRevision) settingsSaveError = failure.message ?: failure.toString()
            return false
        }
        applyState(next)
        if (savedRevision != settingsRevision) return false
        settings = state.settings
        settingsSaveError = null
        settingsDirty = false
        return true
    }

    fun retryPreview() = enqueue { flushSelection() }

    private fun enqueue(action: suspend () -> Unit) {
        scope.launch {
            actions.withLock {
                if (closing) return@withLock
                reportFailure { action() }
            }
        }
    }

    fun scan(source: String) {
        if (!ready || busy || closing) return
        notice = null
        enqueue {
            if (busy || submitting || !flushSelection()) return@enqueue
            bridge.invoke("cam_scan", camJson.encodeToString(ScanReq(source)))
        }
    }

    fun select(ids: List<String>, checked: Boolean) {
        if (busy || submitting || !ready || closing || ids.isEmpty()) return
        settingsTimer?.cancel()
        selectionRevision++
        Snapshot.withMutableSnapshot { ids.forEach { pendingSelection[it] = checked } }
        selectionTimer?.cancel()
        selectionTimer = scope.launch {
            delay(75)
            retryPreview()
        }
    }

    private suspend fun flushSelection(): Boolean {
        if (!flushSettings()) return false
        val changes = pendingSelection.toMap()
        if (changes.isEmpty()) return true
        try {
            for (checked in listOf(false, true)) {
                val ids = changes.filterValues { it == checked }.keys.toList()
                if (ids.isEmpty()) continue
                val raw = bridge.invoke("cam_select", camJson.encodeToString(SelectReq(ids, checked)))
                applyState(camJson.decodeFromString(raw))
                Snapshot.withMutableSnapshot {
                    ids.forEach { id -> if (pendingSelection[id] == checked) pendingSelection.remove(id) }
                }
            }
            selectionSaveFailed = false
        } catch (failure: Exception) {
            if (failure is CancellationException) throw failure
            selectionSaveFailed = true
            throw failure
        }
        return !selectionPending && !settingsDirty
    }

    private fun submissionVersion() = SubmissionVersion(
        settingsRevision, selectionRevision, state.operationId, plan?.id, report?.id,
    )

    fun importFiles() {
        if (canStart && plan?.id?.isNotEmpty() == true) submit(retry = false)
    }

    fun retry() {
        if (canRetry) submit(retry = true)
    }

    private fun submit(retry: Boolean) {
        val captured = submissionVersion()
        submission = captured
        notice = null
        scope.launch {
            var accepted = false
            try {
                actions.withLock {
                    if (!ready || busy || closing) return@withLock
                    reportFailure {
                        if (selectionPending) {
                            flushSelection()
                            return@reportFailure
                        }
                        if (!captured.matches(submissionVersion(), settingsDirty)) return@reportFailure
                        if (!retry && !readiness.canImport) return@reportFailure
                        if (retry) bridge.invoke("cam_retry")
                        else bridge.invoke("cam_import", camJson.encodeToString(ImportReq(requireNotNull(captured.planId))))
                        accepted = true
                    }
                }
            } finally {
                if (!accepted && submission == captured) submission = null
            }
        }
    }

    fun cancel() {
        if (operation.isEmpty()) return
        val id = state.operationId
        cancelPendingId = id
        scope.launch {
            var sent = false
            reportFailure { bridge.invoke("cam_cancel"); sent = true }
            if (!sent && cancelPendingId == id) cancelPendingId = null
        }
    }

    fun refreshDrives() {
        if (refreshingDrives || closing || backgroundOperation != null) return
        refreshingDrives = true
        scope.launch {
            try {
                actions.withLock {
                    if (closing) return@withLock
                    reportFailure {
                        val raw = bridge.invoke("cam_refresh_drives")
                        if (raw.isNotBlank()) applyState(camJson.decodeFromString(raw))
                    }
                }
            } finally {
                refreshingDrives = false
            }
        }
    }

    fun clearError() {
        if (!errorClearAllowed(backgroundOperation)) return
        if (commandError != null) {
            commandError = null
            return
        }
        scope.launch { reportFailure { bridge.invoke("cam_clear_error") } }
    }

    fun backup(id: String) {
        if (id.isBlank() || !backgroundStartAllowed(backgroundOperation, ready, busy, closing)) return
        backgroundOperation = "backup"
        scope.launch {
            try {
                val destination = bridge.chooseDirectory("选择备份目标文件夹")?.trim().orEmpty()
                if (destination.isEmpty() || closing) return@launch
                val raw = bridge.invoke("cam_backup", camJson.encodeToString(BackupReq(id, destination)))
                if (!closing) notice = commandNotice(raw, "备份已完成")
            } catch (failure: Exception) {
                if (failure is CancellationException) throw failure
                if (!closing) commandError = failure.message?.takeIf { it.isNotBlank() } ?: "备份失败"
            } finally {
                backgroundOperation = null
            }
        }
    }

    fun exportReports(id: String) {
        if (id.isBlank() || !backgroundStartAllowed(backgroundOperation, ready, busy, closing)) return
        backgroundOperation = "reports"
        scope.launch {
            try {
                val raw = bridge.invoke("cam_export_reports", camJson.encodeToString(ExportReportsReq(id)))
                if (!closing) notice = commandNotice(raw, "导入报告已导出")
            } catch (failure: Exception) {
                if (failure is CancellationException) throw failure
                if (!closing) commandError = failure.message?.takeIf { it.isNotBlank() } ?: "导出导入报告失败"
            } finally {
                backgroundOperation = null
            }
        }
    }

    private suspend fun reportFailure(action: suspend () -> Unit) {
        try {
            action()
        } catch (failure: Exception) {
            if (failure is CancellationException) throw failure
            commandError = failure.message ?: failure.toString()
        }
    }

    fun motion(reduce: Boolean) {
        reduceMotion = reduce
        bridge.setPreference("reduceMotion", reduce)
    }

    fun chooseDirectory(onSelected: (String) -> Unit) {
        if (choosingDirectory || closing) return
        choosingDirectory = true
        scope.launch {
            try {
                reportFailure {
                    val path = bridge.chooseDirectory("选择本地文件夹或网络位置")
                    if (!closing && !path.isNullOrBlank()) onSelected(path)
                }
            } finally {
                choosingDirectory = false
            }
        }
    }

    fun openDirectory(path: String) {
        scope.launch { reportFailure { bridge.openDirectory(path) } }
    }

    fun openManifestsDirectory() {
        scope.launch { reportFailure { bridge.invoke("cam_open_manifests_directory") } }
    }

    suspend fun historyDetail(id: String): ImportReport =
        camJson.decodeFromString(bridge.invoke("cam_history_detail", camJson.encodeToString(HistoryReq(id))))

    fun saveManifest(id: String) {
        if (id in savingManifestIds || closing) return
        savingManifestIds = savingManifestIds + id
        manifestSaveErrors = manifestSaveErrors - id
        scope.launch {
            try {
                actions.withLock {
                    val raw = bridge.invoke("cam_save_manifest", camJson.encodeToString(HistoryReq(id)))
                    if (raw.isNotBlank()) applyState(camJson.decodeFromString(raw))
                    notice = "导入清单已保存"
                }
            } catch (error: Exception) {
                if (error is CancellationException) throw error
                manifestSaveErrors = manifestSaveErrors + (id to (error.message ?: "保存导入清单失败"))
            } finally {
                savingManifestIds = savingManifestIds - id
            }
        }
    }

    suspend fun destinationFreeBytes(path: String): Long? =
        camJson.decodeFromString<DestinationSpaceResp>(
            bridge.invoke("cam_destination_space", camJson.encodeToString(DestinationSpaceReq(path))),
        ).freeBytes

    suspend fun archiveExamples(settings: AppSettings): List<String> =
        camJson.decodeFromString(
            bridge.invoke("cam_archive_examples", camJson.encodeToString(SettingsReq(settings))),
        )

    fun copyLogs(logs: List<String>, report: ImportReport?) {
        val text = formatLogs(logs, report)
        if (text.isEmpty()) return
        scope.launch {
            reportFailure {
                bridge.copyToClipboard(text)
                notice = "日志已复制到剪贴板"
            }
        }
    }

    fun exportLogs(logs: List<String>, report: ImportReport?) {
        val text = formatLogs(logs, report)
        if (text.isEmpty()) return
        scope.launch {
            reportFailure {
                val saved = bridge.saveTextFile("导出传输日志", "CAM-logs.txt", text)
                if (!saved.isNullOrBlank()) notice = "日志已导出：$saved"
            }
        }
    }

    fun syncWindowTheme(dark: Boolean) {
        scope.launch { runCatching { bridge.applyWindowTheme(dark) } }
    }

    fun dismissClose() {
        confirmClose = false
        closeSaveError = null
    }

    fun closeApp(discardSettings: Boolean = false) {
        if (closing) return
        closing = true
        dismissClose()
        settingsTimer?.cancel()
        selectionTimer?.cancel()
        scope.launch {
            try {
                actions.withLock {
                    if (!discardSettings && !flushSettings()) {
                        closeSaveError = settingsSaveError ?: "设置已更改，请重新保存"
                        return@withLock
                    }
                    reportFailure {
                        bridge.invoke("cam_shutdown")
                        bridge.closeWindow()
                    }
                }
            } finally {
                closing = false
            }
        }
    }
}

internal data class SubmissionVersion(
    val settingsRevision: Int,
    val selectionRevision: Int,
    val operationId: Long,
    val planId: String?,
    val reportId: String?,
) {
    fun matches(current: SubmissionVersion, dirty: Boolean): Boolean = !dirty && this == current
}

internal fun currentActivity(operation: String, operationId: Long, activity: TransferActivity?): TransferActivity? =
    activity?.takeIf { operation.isNotEmpty() && it.kind == operation && it.operationId == operationId }

internal fun completionSound(status: String?, error: String?): ImportSound? = when (status) {
    "completed" -> ImportSound.Success
    "cancelled" -> ImportSound.Cancelled
    "manifest_failed" -> ImportSound.ManifestFailed
    "partial", "failed" -> ImportSound.Failed
    else -> if (!error.isNullOrBlank()) ImportSound.Failed else null
}

internal fun formatLogs(logs: List<String>, report: ImportReport?): String = buildString {
    logs.forEach { line -> if (line.isNotBlank()) append(line).append("\r\n") }
    report?.let { current ->
        current.entries.forEach {
            append(statusLabel(it.status)).append('\t').append(it.source).append('\t')
                .append(it.destination).append('\t').append(it.sha256).append('\t')
                .append(it.error).append("\r\n")
        }
        if (current.manifestPath.isNotBlank()) {
            append("导入清单：").append(current.manifestPath).append("\r\n")
        }
    }
}
