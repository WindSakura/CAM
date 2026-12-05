package cam

import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.window.ComposeViewport
import kotlinx.browser.document

@OptIn(ExperimentalComposeUiApi::class)
fun main() {
    val bridge = WasmTauriBridge()
    ComposeViewport(document.body!!) {
        CamAppRoot(bridge)
    }
}
