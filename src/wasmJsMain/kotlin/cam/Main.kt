package cam

import androidx.compose.ui.window.ComposeViewport

fun main() {
    val bridge = WasmTauriBridge()
    ComposeViewport(configure = { fontFallbackUrl = null }) {
        CamAppRoot(bridge)
    }
}
