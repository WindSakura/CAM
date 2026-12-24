package cam

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp

val pageEdgeClearance = 20.dp

@Composable
fun BottomEdgeFade(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    val canvas = LocalCamColors.current.canvas
    val fade = remember(canvas) {
        Brush.verticalGradient(listOf(canvas.copy(alpha = 0f), canvas))
    }
    Box(modifier) {
        Box(Modifier.fillMaxSize()) { content() }
        Box(
            Modifier.align(Alignment.BottomCenter).fillMaxWidth().height(pageEdgeClearance)
                .testTag("page-bottom-fade").background(fade),
        )
    }
}
