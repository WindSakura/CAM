package cam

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
    fun previewTreeAndBytesFormattingWorkAsExpected() {
        assertEquals("512 B", bytes(512))
        assertEquals("1.5 KB", bytes(1536))
        val lines = previewTree(listOf("Shoot/A7C2/2026-12-12/IMG_1.JPG", "Shoot/A7C2/2026-12-12/IMG_2.JPG"))
        assertEquals(listOf("Shoot", "A7C2", "2026-12-12", "IMG_1.JPG", "IMG_2.JPG"), lines.map { it.name })
        assertEquals(listOf(true, true, true, false, false), lines.map { it.folder })
    }
}
