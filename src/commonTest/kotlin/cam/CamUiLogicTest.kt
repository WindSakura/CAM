package cam

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.serialization.encodeToString
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

class CamUiLogicTest {
    private fun readySettings() = AppSettings(
        destination = "D:\\Library",
        project = "Shoot",
        device = "A7C2",
    )

    private fun readyState(reportStatus: String? = null) = EngineState(
        scanned = true,
        files = listOf(MediaFile(id = "f1", relative = "DCIM/DSC0001.ARW", size = 1024L)),
        selectedIds = listOf("f1"),
        selectedCount = 1,
        selectedBytes = 1024L,
        plan = ArchivePlan(
            id = "p1",
            root = "D:\\Library",
            freeBytes = 10_000_000L,
            totalBytes = 1024L,
            entries = listOf(PlanEntry(id = "f1", size = 1024L)),
        ),
        report = reportStatus?.let {
            ImportReport(
                id = "r1",
                status = it,
                root = "D:\\Library",
                entries = listOf(ReportEntry(status = if (it == "completed") "success" else "failed")),
            )
        },
    )

    @Test
    fun completedReportAdvancesJourneyOnlyWhenStillReady() {
        val done = importReadiness(readyState("completed"), readySettings())
        assertEquals(4, done.stage)
        assertTrue(done.canImport)

        // Clearing destination after a completed import must drop back to stage 2 and disable import.
        val missingDest = importReadiness(readyState("completed"), readySettings().copy(destination = ""))
        assertEquals(2, missingDest.stage)
        assertFalse(missingDest.canImport)

        // Deselecting all files after a completed import must drop back to stage 1.
        val noneSelected = importReadiness(
            readyState("completed").copy(selectedIds = emptyList(), selectedCount = 0, selectedBytes = 0L),
            readySettings(),
        )
        assertEquals(1, noneSelected.stage)
        assertFalse(noneSelected.canImport)
    }

    @Test
    fun transferDockShowsLiveScanDiscoveryAndParsingProgress() {
        val scanningState = EngineState(operation = "scan")
        val discovery = transferDockState(
            state = scanningState,
            activity = TransferActivity(kind = "scan", count = 320, current = "F:\\DCIM\\100MSDCF\\A.ARW"),
            ready = true,
            settingsDirty = false,
            closing = false,
        )
        assertTrue(discovery.summary.contains("已发现 320 个素材"))
        assertNull(discovery.progress)
        assertEquals(DockAction.Cancel, discovery.action)

        val parsing = transferDockState(
            state = scanningState,
            activity = TransferActivity(kind = "scan", index = 160, count = 320, progress = 0.5, current = "F:\\DCIM\\A.ARW"),
            ready = true,
            settingsDirty = false,
            closing = false,
        )
        assertTrue(parsing.summary.contains("已解析 160 / 320 个素材"))
        assertEquals(0.5f, parsing.progress)
    }

    @Test
    fun pendingSelectionAndSubmissionHideReadyStateAndReport() {
        val state = readyState("completed")
        val readiness = importReadiness(state, readySettings())
        val pending = transferDockState(
            state = state,
            activity = null,
            ready = true,
            settingsDirty = false,
            closing = false,
            readiness = readiness,
            selectionPending = true,
        )
        assertEquals("正在更新目录预览", pending.title)
        assertEquals("正在同步已选素材与预览", pending.summary)
        assertEquals(DockAction.Import, pending.action)
        assertFalse(pending.actionEnabled)
        assertFalse(pending.canOpenTarget)

        val submitting = transferDockState(
            state = state,
            activity = null,
            ready = true,
            settingsDirty = false,
            closing = false,
            readiness = readiness,
            submitting = true,
        )
        assertEquals("正在提交导入任务", submitting.title)
        assertEquals("正在提交任务，请稍候", submitting.summary)
        assertEquals(DockAction.Import, submitting.action)
        assertFalse(submitting.actionEnabled)
        assertFalse(submitting.canOpenTarget)
    }

    @Test
    fun backgroundWaitingShowsPreparingWithoutCancelOrProgress() {
        val state = readyState("completed")
        val waitingBackup = transferDockState(
            state = state,
            activity = null,
            ready = true,
            settingsDirty = false,
            closing = false,
            backgroundOperation = "backup",
        )
        assertEquals("正在准备备份", waitingBackup.title)
        assertTrue(waitingBackup.summary.contains("备份目标文件夹"))
        assertEquals(DockAction.Import, waitingBackup.action)
        assertFalse(waitingBackup.actionEnabled)
        assertFalse(waitingBackup.showProgress)
        assertFalse(waitingBackup.canOpenTarget)

        val waitingReports = transferDockState(
            state = state,
            activity = null,
            ready = true,
            settingsDirty = false,
            closing = false,
            backgroundOperation = "reports",
        )
        assertEquals("正在准备报告", waitingReports.title)
        assertTrue(waitingReports.summary.contains("正在准备导出导入报告"))
        assertEquals(DockAction.Import, waitingReports.action)
        assertFalse(waitingReports.actionEnabled)
        assertFalse(waitingReports.showProgress)

        val runningBackup = transferDockState(
            state = state.copy(operation = "backup"),
            activity = null,
            ready = true,
            settingsDirty = false,
            closing = false,
        )
        assertEquals("正在从主盘备份", runningBackup.title)
        assertEquals(DockAction.Cancel, runningBackup.action)
        assertTrue(runningBackup.actionEnabled)
        assertTrue(runningBackup.showProgress)
    }

    @Test
    fun dirtySettingsKeepPreparingAndRunningBackgroundTasksVisible() {
        val state = readyState()
        val waitingBackup = transferDockState(
            state = state,
            activity = null,
            ready = true,
            settingsDirty = true,
            closing = false,
            selectionPending = true,
            backgroundOperation = "backup",
        )
        assertEquals("正在准备备份", waitingBackup.title)
        assertTrue(waitingBackup.summary.contains("备份目标文件夹"))

        val waitingReports = transferDockState(
            state = state,
            activity = null,
            ready = true,
            settingsDirty = true,
            closing = false,
            selectionPending = true,
            backgroundOperation = "reports",
        )
        assertEquals("正在准备报告", waitingReports.title)
        assertTrue(waitingReports.summary.contains("正在准备导出导入报告"))

        val runningBackup = transferDockState(
            state = state.copy(operation = "backup"),
            activity = null,
            ready = true,
            settingsDirty = true,
            closing = false,
            selectionPending = true,
        )
        assertEquals("正在从主盘备份", runningBackup.title)
        assertTrue(runningBackup.summary.contains("正在从主盘备份素材"))

        val runningReports = transferDockState(
            state = state.copy(operation = "reports"),
            activity = null,
            ready = true,
            settingsDirty = true,
            closing = false,
            selectionPending = true,
        )
        assertEquals("正在导出报告", runningReports.title)
        assertTrue(runningReports.summary.contains("正在导出导入报告"))
    }

    @Test
    fun cancellableTasksShowCancellationTitleWhenCancelRequested() {
        for (operation in listOf("scan", "import", "backup", "reports")) {
            val dock = transferDockState(
                state = EngineState(operation = operation, cancelRequested = true),
                activity = null,
                ready = true,
                settingsDirty = false,
                closing = false,
            )
            assertEquals("正在取消任务", dock.title, operation)
            assertEquals("正在取消", dock.actionLabel, operation)
            assertEquals(DockAction.Cancel, dock.action, operation)
            assertFalse(dock.actionEnabled, operation)
        }
        for (operation in listOf("scan", "import", "backup", "reports")) {
            val dock = transferDockState(
                state = EngineState(operation = operation),
                activity = null,
                ready = true,
                settingsDirty = false,
                closing = false,
                cancelPending = true,
            )
            assertEquals("正在取消任务", dock.title, operation)
            assertEquals("正在取消", dock.actionLabel, operation)
            assertEquals(DockAction.Cancel, dock.action, operation)
            assertFalse(dock.actionEnabled, operation)
            assertEquals(
                if (operation == "scan") "正在取消扫描任务" else "正在停止并清理未完成的文件",
                dock.summary,
                operation,
            )
        }
    }

    @Test
    fun finishedImportActivityShowsSavingWithoutCancel() {
        val cancelled = transferDockState(
            state = EngineState(operation = "import"),
            activity = TransferActivity(
                kind = "import",
                label = "导入已取消",
                index = 10,
                count = 10,
                message = "导入已取消",
            ),
            ready = true,
            settingsDirty = false,
            closing = false,
            cancelPending = true,
        )
        assertEquals("导入已取消", cancelled.title)
        assertEquals("正在保存导入记录", cancelled.summary)
        assertTrue(cancelled.action != DockAction.Cancel)
        assertTrue(cancelled.showProgress)

        val finished = transferDockState(
            state = EngineState(operation = "import"),
            activity = TransferActivity(
                kind = "import",
                label = "导入校验完成",
                index = 10,
                count = 10,
                message = "导入校验完成",
            ),
            ready = true,
            settingsDirty = false,
            closing = false,
            cancelPending = false,
        )
        assertEquals("导入校验完成", finished.title)
        assertEquals("正在保存导入记录", finished.summary)
    }

    @Test
    fun pendingCancelClearsWhenOperationEndsOrChanges() {
        assertEquals(5L, pendingCancelFor(5, "import", 5))
        assertNull(pendingCancelFor(5, "", 5))
        assertNull(pendingCancelFor(5, "import", 6))
        assertNull(pendingCancelFor(null, "import", 5))
    }

    @Test
    fun importStatsShowsLargeFileProgressAndNameLast() {
        val small = TransferActivity(
            kind = "import",
            current = "F:\\DCIM\\100MSDCF\\A.ARW",
            index = 3,
            count = 10,
            fileBytes = 130L,
            fileTotal = 260L,
            doneBytes = 1024L * 1024,
            totalBytes = 2048L * 1024,
            speed = 512.0 * 1024,
            progress = 0.5,
        )
        val smallWithFile = importStats(small, withFile = true)
        assertFalse(smallWithFile.contains("当前文件"))
        assertTrue(smallWithFile.endsWith("A.ARW"))
        val smallWithoutFile = importStats(small, withFile = false)
        assertFalse(smallWithoutFile.contains("当前文件"))
        assertFalse(smallWithoutFile.endsWith("A.ARW"))

        val large = small.copy(fileTotal = 200L * 1024 * 1024, fileBytes = 50L * 1024 * 1024)
        val largeWithFile = importStats(large, withFile = true)
        assertTrue(largeWithFile.contains("当前文件"))
        assertTrue(largeWithFile.endsWith("A.ARW"))
        val largeWithoutFile = importStats(large, withFile = false)
        assertFalse(largeWithoutFile.contains("当前文件"))
        assertFalse(largeWithoutFile.endsWith("A.ARW"))
    }

    @Test
    fun emptySourceSettingsChangesDoNotAnnouncePreviewSync() {
        val state = EngineState()
        val readiness = importReadiness(state, AppSettings())
        val dock = transferDockState(
            state = state,
            activity = null,
            ready = true,
            settingsDirty = true,
            closing = false,
            readiness = readiness,
            selectionPending = true,
        )
        assertEquals("需选择素材来源", dock.title)
        assertFalse(dock.title.contains("正在更新目录预览"))
        assertFalse(dock.summary.contains("正在同步配置与预览"))
    }

    @Test
    fun visibleMediaFiltersByQueryAndSelection() {
        val files = listOf(
            MediaFile(id = "a", relative = "DCIM/IMG_001.JPG"),
            MediaFile(id = "b", relative = "CLIP/C0001.MP4"),
        )
        val selected = setOf("a")
        assertEquals(listOf("b"), visibleMedia(files, selected, "mp4", MediaView.All).map { it.id })
        assertEquals(listOf("a"), visibleMedia(files, selected, "", MediaView.Selected).map { it.id })
        assertEquals(listOf("b"), visibleMedia(files, selected, "", MediaView.Unselected).map { it.id })
    }

    @Test
    fun delayedActivityIsIgnoredAfterCompletionOrWhenTheOperationChanges() {
        val copy = TransferActivity(kind = "import", operationId = 5, label = "正在复制素材")
        assertEquals(copy, currentActivity("import", 5, copy))
        assertNull(currentActivity("scan", 6, copy))
        assertNull(currentActivity("import", 7, copy))
        assertNull(currentActivity("", 5, copy))
    }

    @Test
    fun historySummaryAndManifestEntriesUseSeparatePayloads() {
        val state = camJson.decodeFromString<EngineState>("""{"history":[{"id":"r1","entryCount":3,"successCount":2,"skippedCount":1,"manifestPath":"D:\\CAM\\manifest.json"}]}""")
        val summary = state.history.single()
        assertEquals(3, summary.entryCount)
        assertEquals(2, summary.successCount)
        assertEquals(1, summary.skippedCount)
        val report = camJson.decodeFromString<ImportReport>("""{"id":"r1","entries":[{"source":"card.jpg","status":"skipped"}]}""")
        assertEquals(summary.id, report.id)
        assertEquals("card.jpg", report.entries.single().source)
    }

    @Test
    fun legacySummaryFieldsAndNewOptionalFieldsRoundTrip() {
        val legacy = camJson.decodeFromString<ImportSummary>(
            """{"id":"r1","status":"cancelled","root":"/out","engine":"dart","manifestPath":"/m.json","manifestSaved":false,"entryCount":3,"successCount":1,"skippedCount":1,"failedCount":1,"cancelledCount":1}""",
        )
        assertEquals(3, legacy.entryCount)
        assertEquals(1, legacy.successCount)
        assertEquals(1, legacy.skippedCount)
        assertEquals(1, legacy.failedCount)
        assertEquals(1, legacy.cancelledCount)
        assertNull(legacy.copiedCount)
        assertNull(legacy.verifiedCount)
        assertNull(legacy.source)
        assertNull(legacy.totalBytes)

        val detailed = camJson.decodeFromString<ImportSummary>(
            """{"id":"r2","copiedCount":5,"verifiedCount":4,"source":"F:\\DCIM","totalBytes":12345}""",
        )
        assertEquals(5, detailed.copiedCount)
        assertEquals(4, detailed.verifiedCount)
        assertEquals("F:\\DCIM", detailed.source)
        assertEquals(12345L, detailed.totalBytes)

        val settings = camJson.decodeFromString<AppSettings>("""{"copyMode":"externalFastCopy","externalFastCopyPath":"/opt/fastcopy"}""")
        assertEquals("externalFastCopy", settings.copyMode)
        assertEquals("/opt/fastcopy", settings.externalFastCopyPath)
        val roundTrip = camJson.decodeFromString<AppSettings>(camJson.encodeToString(settings))
        assertEquals(settings.copyMode, roundTrip.copyMode)
        assertEquals(settings.externalFastCopyPath, roundTrip.externalFastCopyPath)
    }

    @Test
    fun categoryAndLayerKeysRemainComplete() {
        assertEquals(setOf("photo", "video", "proxy", "sidecar"), categories.keys)
        assertEquals(setOf("project", "device", "date", "original", "format"), layers.keys)
        assertTrue(categories.values.all { it.isNotBlank() })
        assertTrue(layers.values.all { it.isNotBlank() })
    }

    @Test
    fun archiveSchemeNameSeparatesPresetModifiedAndOriginalBranches() {
        val preset = archiveSchemeName(ArchiveRules())
        val modifiedLayers = archiveSchemeName(ArchiveRules().copy(layers = listOf("date", "project")))
        val modifiedFilename = archiveSchemeName(ArchiveRules().copy(filename = "{date}"))
        val original = archiveSchemeName(ArchiveRules(mode = "original"))
        val unknown = archiveSchemeName(ArchiveRules(mode = "other"))
        assertEquals(preset, archiveSchemeName(ArchiveRules()))
        assertEquals(modifiedLayers, modifiedFilename)
        assertEquals(modifiedLayers, unknown)
        assertTrue(preset.isNotBlank())
        assertTrue(modifiedLayers.isNotBlank())
        assertTrue(original.isNotBlank())
        assertTrue(preset != modifiedLayers)
        assertTrue(preset != original)
        assertTrue(modifiedLayers != original)
    }

    @Test
    fun completionSoundCoversReportStatusesAndFailureFallback() {
        assertEquals(ImportSound.Success, completionSound("completed", null))
        assertEquals(ImportSound.Cancelled, completionSound("cancelled", null))
        assertEquals(ImportSound.ManifestFailed, completionSound("manifest_failed", null))
        assertEquals(ImportSound.Failed, completionSound("partial", null))
        assertEquals(ImportSound.Failed, completionSound("failed", null))
        assertEquals(ImportSound.Failed, completionSound(null, "spawn failed"))
        assertEquals(ImportSound.Failed, completionSound("unknown", "spawn failed"))
        assertEquals(ImportSound.Success, completionSound("completed", "stale error"))
        assertNull(completionSound(null, null))
        assertNull(completionSound("unknown", " "))
    }

    @Test
    fun formatLogsUsesOnlySelectedInputAndSkipsBlankMaterial() {
        val report = ImportReport(
            id = "r1",
            manifestPath = "/picked/manifest.json",
            entries = listOf(
                ReportEntry(source = "picked.jpg", destination = "/out/picked.jpg", status = "success", sha256 = "abc"),
            ),
        )
        val text = formatLogs(listOf("picked-log", "  ", ""), report)
        assertTrue(text.contains("picked-log"))
        assertTrue(text.contains("picked.jpg"))
        assertTrue(text.contains("/out/picked.jpg"))
        assertTrue(text.contains("/picked/manifest.json"))
        assertFalse(text.contains("state-log"))
        assertFalse(text.contains("state.jpg"))
        assertFalse(text.contains("/state/manifest.json"))
        assertEquals("", formatLogs(emptyList(), null))
        assertEquals("", formatLogs(listOf(" ", ""), ImportReport(manifestPath = " ")))
        assertEquals("only-log\r\n", formatLogs(listOf("only-log"), null))
    }

    @Test
    fun gapOptionsRetainCustomSettingsAndSortPresets() {
        assertEquals(listOf("30", "60", "77", "90", "120", "240"), gapOptions(77).map { it.first })
        assertEquals(1, gapOptions(90).count { it.first == "90" })
    }

    @Test
    fun dirtyOrReplacedPreviewInvalidatesAQueuedSubmission() {
        val state = readyState("partial")
        val settings = readySettings().copy(project = "Changed")
        assertFalse(importReadiness(state, settings, settingsDirty = true).canImport)
        val click = SubmissionVersion(1, 2, 3, state.plan?.id, state.report?.id)
        assertFalse(click.matches(click, dirty = true))
        assertFalse(click.matches(click.copy(settingsRevision = 2), dirty = false))
        assertFalse(click.matches(click.copy(selectionRevision = 3), dirty = false))
        assertFalse(click.matches(click.copy(operationId = 4), dirty = false))
        assertFalse(click.matches(click.copy(planId = "p2"), dirty = false))
        assertFalse(click.matches(click.copy(reportId = "r2"), dirty = false))
        val freshClick = click.copy(settingsRevision = 2, planId = "p2")
        assertTrue(freshClick.matches(freshClick, dirty = false))
    }

    @Test
    fun repeatedIdsDoNotProduceCollidingRowsOrDuplicateSelection() {
        val batches = listOf(
            MediaBatch(id = "same", date = "one", ids = listOf("a", "a", "missing")),
            MediaBatch(id = "same", date = "two", ids = listOf("a", "b")),
        )
        val files = listOf(MediaFile(id = "a", size = 10), MediaFile(id = "b", size = 20)).associateBy { it.id }
        val groups = groupVisibleMedia(batches, setOf("a", "b", "missing"), files)
        assertEquals(listOf("a", "b"), groups.flatMap { it.dateIds })
        assertEquals(listOf(10L, 20L), groups.flatMap { it.batches }.map { it.bytes })
        assertEquals(2, groups.flatMap { it.batches }.distinctBy { it.key }.size)
        assertEquals(groups[1].batches[0].key, groupVisibleMedia(batches, setOf("b"), files).single().batches.single().key)
    }

    @Test
    fun previewTreeAndBytesFormattingWorkAsExpected() {
        assertEquals("512 B", bytes(512))
        assertEquals("1.5 KB", bytes(1536))
        val lines = previewTree(listOf("Shoot/A7C2/2026-12-12/IMG_1.JPG", "Shoot/A7C2/2026-12-12/IMG_2.JPG"))
        assertEquals(listOf("Shoot", "A7C2", "2026-12-12", "IMG_1.JPG", "IMG_2.JPG"), lines.map { it.name })
        assertEquals(listOf(true, true, true, false, false), lines.map { it.folder })
    }

    @Test
    fun manifestFailedReportUsesDistinctStatusAndWarningSummary() {
        assertEquals("清单保存失败", statusLabel("manifest_failed"))
        val state = readyState("manifest_failed")
        val dock = transferDockState(state, activity = null, ready = true, settingsDirty = false, closing = false)
        assertEquals("清单保存失败", dock.title)
        assertEquals(DockTone.Warning, dock.tone)
        assertTrue(dock.summary.contains("导入清单未保存"))
        assertFalse(dock.summary.contains("部分文件失败"))
    }

    @Test
    fun insufficientProbedSpaceBlocksSubmissionWithoutPlan() {
        val state = readyState().copy(
            plan = null,
            files = listOf(MediaFile(id = "f1", relative = "DCIM/BIG.ARW", size = 8L * 1024 * 1024)),
            selectedBytes = 8L * 1024 * 1024,
        )
        val blocked = importReadiness(state, readySettings(), destinationFreeBytes = 1024L)
        assertFalse(blocked.canImport)
    }

    @Test
    fun zeroByteSelectionStillReservesSpace() {
        val reserve = DESTINATION_RESERVE_BYTES
        assertTrue(destinationSpaceInsufficient(reserve - 1L, 0L))
        assertFalse(destinationSpaceInsufficient(reserve, 0L))
        val zeroState = readyState().copy(
            files = listOf(MediaFile(id = "f1", relative = "DCIM/EMPTY.JPG", size = 0L)),
            selectedBytes = 0L,
            plan = ArchivePlan(
                id = "p1",
                root = "D:\\Library",
                freeBytes = reserve - 1L,
                totalBytes = 0L,
                entries = listOf(PlanEntry(id = "f1", size = 0L)),
            ),
        )
        assertFalse(importReadiness(zeroState, readySettings()).canImport)
        val enough = zeroState.copy(plan = zeroState.plan!!.copy(freeBytes = reserve))
        assertTrue(importReadiness(enough, readySettings()).canImport)
    }

    @Test
    fun nullPlanFreeBytesFallsBackToProbedSpace() {
        val state = readyState().copy(
            selectedBytes = 8L * 1024 * 1024,
            plan = ArchivePlan(
                id = "p1",
                root = "D:\\Library",
                freeBytes = null,
                totalBytes = 8L * 1024 * 1024,
                entries = listOf(PlanEntry(id = "f1", size = 8L * 1024 * 1024)),
            ),
        )
        val blocked = importReadiness(state, readySettings(), destinationFreeBytes = DESTINATION_RESERVE_BYTES)
        assertFalse(blocked.canImport)
        val enough = importReadiness(state, readySettings(), destinationFreeBytes = 9L * 1024 * 1024)
        assertTrue(enough.canImport)
    }

    @Test
    fun completedReportDoesNotBypassInsufficientProbedSpace() {
        val state = readyState("completed").copy(
            selectedBytes = 8L * 1024 * 1024,
            plan = ArchivePlan(
                id = "p1",
                root = "D:\\Library",
                freeBytes = null,
                totalBytes = 8L * 1024 * 1024,
                entries = listOf(PlanEntry(id = "f1", size = 8L * 1024 * 1024)),
            ),
        )
        val blocked = importReadiness(state, readySettings(), destinationFreeBytes = 1024L)
        assertFalse(blocked.canImport)
        val enough = importReadiness(state, readySettings(), destinationFreeBytes = 9L * 1024 * 1024)
        assertEquals(4, enough.stage)
        assertTrue(enough.canImport)
    }

    @Test
    fun destinationSpaceRetainsKnownInsufficiencyAcrossSequenceOnlyRecheck() {
        val key = DestinationSpaceKey(
            path = "D:\\Library",
            ready = true,
            sequence = 1,
            planId = "p1",
            settingsDirty = false,
            selectionPending = false,
        )
        val previous = DestinationSpaceProbe(key, DestinationSpaceState(freeBytes = 1024L))
        val refreshed = key.copy(sequence = 2)
        assertEquals(DestinationSpaceState(freeBytes = 1024L), destinationSpaceState(null, refreshed, previous))
        val started = destinationSpaceProbingProbe(previous, refreshed)
        assertEquals(refreshed, started.key)
        assertEquals(1024L, started.state.freeBytes)
        assertTrue(started.state.probing)
        assertEquals(1024L, destinationSpaceState(null, refreshed, started).freeBytes)
        assertEquals(DestinationSpaceState(freeBytes = 9999L), destinationSpaceState(9999L, refreshed, previous))
        assertEquals(DestinationSpaceState(probing = true), destinationSpaceState(null, refreshed.copy(path = "E:\\Other"), previous))
        assertEquals(DestinationSpaceState(probing = true), destinationSpaceState(null, refreshed.copy(planId = "p2"), previous))
    }

    @Test
    fun destinationSpaceFullKeyRejectsStaleResponses() {
        val key = DestinationSpaceKey(
            path = "D:\\Library",
            ready = true,
            sequence = 5,
            planId = "p1",
            settingsDirty = false,
            selectionPending = false,
        )
        assertTrue(destinationSpaceResultApplies(key, key, null))
        assertFalse(destinationSpaceResultApplies(key.copy(sequence = 6), key, null))
        assertFalse(destinationSpaceResultApplies(key.copy(path = "E:\\Other"), key, null))
        assertFalse(destinationSpaceResultApplies(key.copy(planId = "p2"), key, null))
        assertFalse(destinationSpaceResultApplies(key.copy(ready = false), key, null))
        assertFalse(destinationSpaceResultApplies(key.copy(settingsDirty = true), key, null))
        assertFalse(destinationSpaceResultApplies(key.copy(selectionPending = true), key, null))
        assertFalse(destinationSpaceResultApplies(key, key, 1024L))
    }

    @Test
    fun archiveRulesAndSettingsExposeNewDefaultsAcrossLegacyPayloads() {
        val rules = ArchiveRules()
        assertTrue(rules.preserveSequences)
        assertFalse(rules.flattenProxies)
        val legacyRules = camJson.decodeFromString<ArchiveRules>("""{"mode":"organized","layers":["date"]}""")
        assertTrue(legacyRules.preserveSequences)
        assertFalse(legacyRules.flattenProxies)
        val custom = rules.copy(preserveSequences = false, flattenProxies = true)
        val roundTrip = camJson.decodeFromString<ArchiveRules>(camJson.encodeToString(custom))
        assertFalse(roundTrip.preserveSequences)
        assertTrue(roundTrip.flattenProxies)

        assertFalse(AppSettings().watchCards)
        val legacySettings = camJson.decodeFromString<AppSettings>("""{"project":"Shoot"}""")
        assertFalse(legacySettings.watchCards)
        val watching = camJson.decodeFromString<AppSettings>(camJson.encodeToString(AppSettings().copy(watchCards = true)))
        assertTrue(watching.watchCards)
    }

    @Test
    fun cardWatchBuildsBaselineThenDetectsArrivalsByLetterAndSerial() {
        val card = DriveInfo(path = "F:\\", label = "A7C2", serial = "1001", removable = true)
        val network = DriveInfo(path = "Z:\\", label = "NAS", serial = "9001", removable = true, network = true)
        val fixed = DriveInfo(path = "C:\\", label = "System", serial = "0001", removable = false)
        val blankPath = DriveInfo(path = " ", label = "Broken", serial = "1001", removable = true)

        val baseline = cardWatchStep(null, listOf(card, card.copy(label = "Duplicate"), network, fixed, blankPath))
        assertTrue(baseline.baseline)
        assertTrue(baseline.arrivals.isEmpty())
        assertTrue(baseline.removed.isEmpty())
        assertFalse(baseline.changed)
        assertEquals(listOf(card.path), baseline.cards.map { it.path })

        val unchanged = cardWatchStep(baseline.cards, listOf(card.copy(label = "Renamed", free = 10L), fixed))
        assertFalse(unchanged.baseline)
        assertTrue(unchanged.arrivals.isEmpty())
        assertFalse(unchanged.changed)
        assertEquals(card.path, unchanged.cards.single().path)

        val sameLetterNewSerial = cardWatchStep(baseline.cards, listOf(card.copy(serial = "1002")))
        assertTrue(sameLetterNewSerial.changed)
        assertEquals(listOf("1002"), sameLetterNewSerial.arrivals.map { it.serial })
        assertEquals(listOf("1001"), sameLetterNewSerial.removed.map { it.serial })

        val sameSerialNewLetter = cardWatchStep(baseline.cards, listOf(card, card.copy(path = "G:\\")))
        assertEquals(listOf("G:\\"), sameSerialNewLetter.arrivals.map { it.path })
        assertTrue(sameSerialNewLetter.removed.isEmpty())

        val unplugged = cardWatchStep(baseline.cards, listOf(network, fixed))
        assertTrue(unplugged.arrivals.isEmpty())
        assertEquals(listOf(card.path), unplugged.removed.map { it.path })
        assertTrue(unplugged.changed)
        assertTrue(unplugged.cards.isEmpty())
    }

    @Test
    fun cardWatchIdentityNormalizesPathCaseAndTrimsSerial() {
        val card = DriveInfo(path = "F:\\", label = "A7C2", serial = "1001", removable = true)
        val baseline = cardWatchStep(null, listOf(card))
        val sameCard = DriveInfo(path = " f:\\ ", label = "Other", serial = " 1001 ", removable = true)
        val step = cardWatchStep(baseline.cards, listOf(sameCard))
        assertTrue(step.arrivals.isEmpty())
        assertFalse(step.changed)
        assertEquals(1, step.cards.size)
    }

    @Test
    fun cardArrivalNoticeNamesEveryNewCardForManualAction() {
        val notice = cardArrivalNotice(
            listOf(
                DriveInfo(path = "F:\\", label = "A7C2", serial = "1", removable = true),
                DriveInfo(path = "G:\\", label = "  ", serial = "2", removable = true),
            ),
        )
        assertTrue(notice.contains("F:\\"))
        assertTrue(notice.contains("A7C2"))
        assertTrue(notice.contains("G:\\"))
        assertTrue(notice.contains("扫描"))
        assertTrue(notice.isNotBlank())
    }

    @Test
    fun completionSoundOnlyFollowsAnImportTransitionToIdle() {
        assertTrue(importCompleted("import", ""))
        assertFalse(importCompleted("backup", ""))
        assertFalse(importCompleted("reports", ""))
        assertFalse(importCompleted("import", "backup"))
        assertFalse(importCompleted("import", "review"))
        assertFalse(importCompleted("scan", ""))
        assertFalse(importCompleted("", ""))
    }

    @Test
    fun backgroundCommandsGuardConcurrencyErrorsAndResultText() {
        assertTrue(backgroundStartAllowed(null, ready = true, busy = false, closing = false))
        assertFalse(backgroundStartAllowed("backup", ready = true, busy = false, closing = false))
        assertFalse(backgroundStartAllowed("reports", ready = true, busy = false, closing = false))
        assertFalse(backgroundStartAllowed(null, ready = false, busy = false, closing = false))
        assertFalse(backgroundStartAllowed(null, ready = true, busy = true, closing = false))
        assertFalse(backgroundStartAllowed(null, ready = true, busy = false, closing = true))

        assertTrue(errorClearAllowed(null))
        assertFalse(errorClearAllowed("backup"))
        assertFalse(errorClearAllowed("reports"))

        assertEquals("done", commandNotice("  done  ", "fallback"))
        assertEquals("fallback", commandNotice("   ", "fallback"))
    }

    @Test
    fun saveManifestSurvivesNavigationAndUpdatesSameIdReport() {
        val gate = CompletableDeferred<Unit>()
        val initialReport = ImportReport(
            id = "rep-1",
            status = "manifest_failed",
            root = "/out",
            manifestPath = "/manifests/old.json",
            entries = listOf(ReportEntry("/card/A.JPG", "/out/A.JPG", 10L, "success", "abc")),
        )
        val updatedReport = initialReport.copy(status = "completed", manifestPath = "/manifests/new.json")
        val initialState = EngineState(
            sequence = 1,
            report = initialReport,
            history = listOf(ImportSummary(id = "rep-1", status = "manifest_failed", root = "/out", manifestPath = "/manifests/old.json", manifestSaved = false, entryCount = 1, successCount = 1)),
        )
        val updatedState = EngineState(
            sequence = 2,
            report = updatedReport,
            history = listOf(ImportSummary(id = "rep-1", status = "completed", root = "/out", manifestPath = "/manifests/new.json", manifestSaved = true, entryCount = 1, successCount = 1)),
        )
        var exported = ""
        val bridge = object : PlatformBridge {
            override val isTauri = true
            override val isMacOs = false
            override suspend fun invoke(cmd: String, payloadJson: String): String = when (cmd) {
                "cam_initialize" -> camJson.encodeToString(initialState)
                "cam_save_manifest" -> {
                    gate.await()
                    camJson.encodeToString(updatedState)
                }
                else -> ""
            }
            override suspend fun listen(event: String, onPayload: (String) -> Unit): () -> Unit = {}
            override suspend fun chooseDirectory(title: String): String? = null
            override suspend fun chooseFile(title: String, filterName: String, extensions: List<String>): String? = null
            override suspend fun saveTextFile(title: String, defaultName: String, content: String): String? {
                exported = content
                return "/tmp/CAM-logs.txt"
            }
            override suspend fun openDirectory(path: String) {}
            override suspend fun copyToClipboard(text: String) {}
            override fun getPreference(key: String, default: Boolean): Boolean = default
            override fun setPreference(key: String, value: Boolean) {}
            override fun beep(sound: ImportSound) {}
            override suspend fun applyWindowTheme(dark: Boolean) {}
            override suspend fun closeWindow() {}
        }
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        val controller = CamController(scope, bridge)
        val startJob = scope.launch { controller.start() }
        assertEquals("manifest_failed", controller.report?.status)
        controller.navigate(2)
        controller.saveManifest("rep-1")
        assertTrue("rep-1" in controller.savingManifestIds)
        controller.navigate(0)
        gate.complete(Unit)
        assertFalse("rep-1" in controller.savingManifestIds)
        assertEquals("completed", controller.report?.status)
        assertEquals("/manifests/new.json", controller.report?.manifestPath)
        assertTrue(controller.state.history.single().manifestSaved)
        controller.exportLogs(controller.state.logs, controller.state.report)
        assertTrue(exported.contains("/manifests/new.json"))
        startJob.cancel()
        scope.cancel()
    }
}
