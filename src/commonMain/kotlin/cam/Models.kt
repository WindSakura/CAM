package cam

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlin.math.roundToLong

val camJson = Json {
    ignoreUnknownKeys = true
    encodeDefaults = true
    explicitNulls = false
}

@Serializable
data class ArchiveRules(
    val mode: String = "organized",
    val layers: List<String> = listOf("project", "device", "date"),
    val separatePhotos: Boolean = true,
    val separateSidecars: Boolean = true,
    val renameLrf: Boolean = false,
    val filename: String = "",
)

@Serializable
data class AppSettings(
    val destination: String = "",
    val project: String = "",
    val device: String = "",
    val gapMinutes: Int = 90,
    val categories: List<String> = listOf("photo", "video", "proxy", "sidecar"),
    val rules: ArchiveRules = ArchiveRules(),
    val sound: Boolean = true,
    val bindings: Map<String, String> = emptyMap(),
    val copyMode: String = "dart",
    val externalFastCopyPath: String = "",
    val themeMode: String = "system",
)

@Serializable
data class MediaFile(
    val id: String = "",
    val source: String = "",
    val relative: String = "",
    val name: String = "",
    val size: Long = 0L,
    val capturedMs: Long = 0L,
    val date: String = "",
    val dateSource: String = "modified",
    val dateLabel: String = "文件修改时间（备用）",
    val category: String = "photo",
    val model: String? = null,
)

@Serializable
data class MediaBatch(
    val id: String = "",
    val date: String = "",
    val start: String = "",
    val end: String = "",
    val bytes: Long = 0L,
    val ids: List<String> = emptyList(),
)

@Serializable
data class DriveInfo(
    val path: String = "",
    val label: String = "",
    val serial: String = "",
    val removable: Boolean = false,
    val network: Boolean = false,
    val free: Long? = null,
    val total: Long? = null,
)

@Serializable
data class PlanEntry(
    val id: String = "",
    val source: String = "",
    val destination: String = "",
    val relative: String = "",
    val size: Long = 0L,
)

@Serializable
data class ArchivePlan(
    val id: String = "",
    val root: String = "",
    val freeBytes: Long? = null,
    val totalBytes: Long = 0L,
    val warnings: List<String> = emptyList(),
    val entries: List<PlanEntry> = emptyList(),
)

@Serializable
data class ReportEntry(
    val source: String = "",
    val destination: String = "",
    val size: Long = 0L,
    val status: String = "",
    val sha256: String = "",
    val error: String = "",
)

@Serializable
data class ImportReport(
    val id: String = "",
    val status: String = "",
    val started: String = "",
    val finished: String = "",
    val root: String = "",
    val engine: String = "dart",
    val manifestPath: String = "",
    val entries: List<ReportEntry> = emptyList(),
)

@Serializable
data class TransferActivity(
    val kind: String = "",
    val label: String = "",
    val current: String = "",
    val index: Int = 0,
    val count: Int = 0,
    val fileBytes: Long = 0L,
    val fileTotal: Long = 0L,
    val doneBytes: Long = 0L,
    val totalBytes: Long = 0L,
    val speed: Double = 0.0,
    val progress: Double = 0.0,
    val message: String? = null,
)

@Serializable
data class EngineState(
    val version: String = camVersion,
    val protocol: Int = 1,
    val os: String = "windows",
    val dataDirectory: String = "",
    val settings: AppSettings = AppSettings(),
    val source: String = "",
    val operation: String = "",
    val cancelRequested: Boolean = false,
    val error: String? = null,
    val scanned: Boolean = false,
    val scanWarnings: List<String> = emptyList(),
    val files: List<MediaFile> = emptyList(),
    val selectedIds: List<String> = emptyList(),
    val selectedCount: Int = 0,
    val selectedBytes: Long = 0L,
    val batches: List<MediaBatch> = emptyList(),
    val drives: List<DriveInfo> = emptyList(),
    val plan: ArchivePlan? = null,
    val report: ImportReport? = null,
    val history: List<ImportReport> = emptyList(),
    val logs: List<String> = emptyList(),
)

fun bytes(value: Number): String {
    var amount = value.toDouble()
    val units = listOf("B", "KB", "MB", "GB", "TB")
    var unit = 0
    while (amount >= 1024.0 && unit < units.lastIndex) {
        amount /= 1024.0
        unit++
    }
    if (unit == 0) return "${amount.toLong()} B"
    val tenths = (amount * 10.0).roundToLong()
    val whole = tenths / 10L
    val frac = kotlin.math.abs(tenths % 10L)
    return "$whole.$frac ${units[unit]}"
}

fun statusLabel(status: String): String = when (status) {
    "completed" -> "全部校验完成"
    "partial" -> "部分文件失败"
    "cancelled" -> "任务已取消"
    "success" -> "校验成功"
    "skipped" -> "一致，已跳过"
    "failed" -> "失败"
    else -> status
}

val categories = linkedMapOf(
    "photo" to "照片 / RAW",
    "video" to "视频",
    "proxy" to "代理",
    "sidecar" to "附属文件",
)

val layers = linkedMapOf(
    "project" to "项目名称",
    "device" to "设备名称",
    "date" to "拍摄日期",
    "original" to "原始目录",
    "format" to "文件格式",
)

val allCopyModes = linkedMapOf(
    "dart" to "CAM 标准复制",
    "externalFastCopy" to "外部 FastCopy",
    "embeddedFastCopy" to "内置 FastCopy 核心",
)

fun availableCopyModes(os: String): Map<String, String> =
    if (os.equals("windows", ignoreCase = true)) allCopyModes
    else linkedMapOf("dart" to "CAM 标准复制")
