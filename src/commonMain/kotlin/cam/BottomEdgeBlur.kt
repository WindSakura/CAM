package cam

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import io.github.suqi8.coui.kmp.blur.BlendColorEntry
import io.github.suqi8.coui.kmp.blur.BlurDefaults
import io.github.suqi8.coui.kmp.blur.ProgressiveBlur
import io.github.suqi8.coui.kmp.blur.layerBackdrop
import io.github.suqi8.coui.kmp.blur.progressiveTextureBlur
import io.github.suqi8.coui.kmp.blur.rememberLayerBackdrop

val pageEdgeClearance = 56.dp

@Composable
fun BottomEdgeBlur(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    val canvas = LocalCamColors.current.canvas
    val backdrop = rememberLayerBackdrop {
        drawRect(canvas)
        drawContent()
    }
    Box(modifier) {
        Box(Modifier.fillMaxSize().layerBackdrop(backdrop)) { content() }
        Box(
            Modifier.align(Alignment.BottomCenter).fillMaxWidth().height(pageEdgeClearance)
                .testTag("page-bottom-blur")
                .progressiveTextureBlur(
                    backdrop = backdrop,
                    shape = RectangleShape,
                    gradient = ProgressiveBlur.Bottom.copy(curve = 2.2f),
                    blurRadius = 10f,
                    colors = BlurDefaults.blurColors(blendColors = listOf(BlendColorEntry(canvas))),
                ),
        )
    }
}
