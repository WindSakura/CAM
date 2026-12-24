package cam

data class ImportReadiness(
    val stage: Int,
    val title: String,
    val summary: String,
    val canImport: Boolean,
)

internal const val DESTINATION_RESERVE_BYTES = 1024L * 1024L
internal const val DESTINATION_SPACE_INSUFFICIENT_TITLE = "目标磁盘空间不足"

internal fun destinationRequiredBytes(totalBytes: Long): Long =
    if (totalBytes > Long.MAX_VALUE - DESTINATION_RESERVE_BYTES) Long.MAX_VALUE
    else totalBytes + DESTINATION_RESERVE_BYTES

internal fun destinationSpaceInsufficient(freeBytes: Long?, totalBytes: Long): Boolean =
    freeBytes != null && freeBytes >= 0L && freeBytes < destinationRequiredBytes(totalBytes)

fun importReadiness(
    state: EngineState,
    settings: AppSettings,
    ready: Boolean = true,
    settingsDirty: Boolean = false,
    closing: Boolean = false,
    destinationFreeBytes: Long? = state.plan?.freeBytes,
): ImportReadiness {
    if (closing) {
        return ImportReadiness(0, "正在退出", "程序正在关闭，无法开始导入任务", false)
    }
    if (!ready) {
        return ImportReadiness(0, "引擎未就绪", "正在连接本地传输引擎，请稍候", false)
    }
    val operation = state.operation
    if (operation == "scan") {
        return ImportReadiness(0, "正在扫描素材", "正在扫描来源素材，扫描完成后可选择导入内容", false)
    }
    if (operation == "plan") {
        return ImportReadiness(3, "正在生成预览", "正在计算目标路径与可用空间，请稍候", false)
    }
    if (operation == "backup") {
        return ImportReadiness(0, "正在从主盘备份", "正在从主盘备份素材，请稍候", false)
    }
    if (operation == "reports") {
        return ImportReadiness(0, "正在导出报告", "正在导出导入报告，请稍候", false)
    }
    if (settingsDirty) {
        return ImportReadiness(2, "设置已修改", "配置已变更，正在等待预览同步", false)
    }
    if (operation == "import") {
        return ImportReadiness(
            3,
            if (state.cancelRequested) "正在取消任务" else "正在导入素材",
            "当前已有导入任务正在执行，无法开始新任务",
            false,
        )
    }
    if (operation.isNotEmpty()) {
        return ImportReadiness(
            0,
            if (operation == "devices") "正在读取存储卡或磁盘" else "正在执行后台任务",
            "任务进行中，请稍候",
            false,
        )
    }
    val readiness = importPlanReadiness(state, settings, destinationFreeBytes)
    return if (state.report?.status == "completed" && readiness.canImport) readiness.copy(stage = 4) else readiness
}

private fun importPlanReadiness(
    state: EngineState,
    settings: AppSettings,
    destinationFreeBytes: Long?,
): ImportReadiness {
    if (!state.scanned) {
        return ImportReadiness(0, "需选择素材来源", "请选择存储卡、磁盘或文件夹并开始扫描", false)
    }
    if (state.files.isEmpty()) {
        return ImportReadiness(0, "未发现素材", "当前来源未识别到可用媒体素材，请更换来源或重新扫描", false)
    }
    if (state.selectedCount <= 0) {
        return ImportReadiness(1, "未选择素材", "请在批次列表中勾选素材，或检查“需要导入的类别”设置", false)
    }
    if (settings.destination.trim().isEmpty()) {
        return ImportReadiness(2, "缺少目标素材库", "请设置目标素材库路径", false)
    }
    val plan = state.plan
    val totalBytes = when {
        plan != null && plan.totalBytes > 0L -> plan.totalBytes
        state.selectedBytes > 0L -> state.selectedBytes
        plan != null -> plan.entries.sumOf { it.size }
        else -> 0L
    }
    if (destinationSpaceInsufficient(destinationFreeBytes, totalBytes)) {
        return destinationSpaceInsufficientReadiness(destinationFreeBytes, totalBytes)
    }
    if (settings.project.trim().isEmpty()) {
        return ImportReadiness(2, "缺少项目名称", "请填写项目名称", false)
    }
    if (settings.device.trim().isEmpty()) {
        return ImportReadiness(2, "缺少相机名称", "请填写相机名称", false)
    }
    if (plan == null) {
        val err = state.error.orEmpty().trim()
        if (err.contains("空间不足")) {
            return ImportReadiness(3, DESTINATION_SPACE_INSUFFICIENT_TITLE, err, false)
        }
        val summary = if (err.isNotEmpty()) "预览未生成：$err" else "尚未生成目标路径预览，请检查配置或重新生成"
        return ImportReadiness(3, "预览未生成", summary, false)
    }
    if (plan.entries.size != state.selectedCount) {
        return ImportReadiness(
            3,
            "预览条目数量不一致",
            "已选 ${state.selectedCount} 个素材，但预览中包含 ${plan.entries.size} 个条目，请重新生成预览",
            false,
        )
    }
    val freeBytes = destinationFreeBytes
    val summary = if (freeBytes != null && freeBytes >= 0L) {
        "已选 ${state.selectedCount} 个素材 · ${bytes(totalBytes)} · 目标可用空间 ${bytes(freeBytes)}"
    } else {
        "已选 ${state.selectedCount} 个素材 · ${bytes(totalBytes)} · 目标可用空间未知"
    }
    return ImportReadiness(3, "准备就绪", summary, true)
}

private fun destinationSpaceInsufficientReadiness(freeBytes: Long?, totalBytes: Long): ImportReadiness =
    ImportReadiness(
        3,
        DESTINATION_SPACE_INSUFFICIENT_TITLE,
        "目标磁盘剩余可用空间（${bytes(freeBytes ?: 0L)}）小于待导入素材大小（${bytes(totalBytes)}）与 1 MB 预留",
        false,
    )
