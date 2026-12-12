package cam

import androidx.compose.animation.animateColor
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.animateDp
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.core.updateTransition
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.interaction.collectIsHoveredAsState
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import io.github.suqi8.coui.kmp.basic.Text
import io.github.suqi8.coui.kmp.squircle.SquircleShape
import io.github.suqi8.coui.kmp.theme.COUIRoundCorner
import io.github.suqi8.coui.kmp.theme.COUITheme

@Composable
fun CamSidebar(selectedPage: Int, reduceMotion: Boolean, onPageSelected: (Int) -> Unit) {
    val p = LocalCamColors.current
    Column(Modifier.width(196.dp).fillMaxHeight().padding(18.dp)) {
        Row(Modifier.padding(start = 8.dp, top = 16.dp, bottom = 34.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(36.dp).background(p.accent, SquircleShape(COUIRoundCorner.M)), contentAlignment = Alignment.Center) {
                CamIcon("card", Modifier.size(22.dp), p.onAccent)
            }
            Spacer(Modifier.width(11.dp))
            Text("CAM", style = COUITheme.textStyles.headlineM, color = p.ink)
        }
        val items = listOf("import" to "素材导入", "structure" to "存储结构", "log" to "传输记录", "settings" to "软件设置")
        Column(Modifier.selectableGroup()) {
            items.forEachIndexed { index, (icon, title) ->
                NavigationItem(index, icon, title, selectedPage == index, reduceMotion) { onPageSelected(index) }
                Spacer(Modifier.height(6.dp))
            }
        }
        Spacer(Modifier.weight(1f))
        Column(Modifier.padding(horizontal = 12.dp, vertical = 12.dp)) {
            Label("本地导入 · SHA-256")
            Spacer(Modifier.height(5.dp))
            Label("CAM $camVersion  /  COUI")
        }
    }
}

@Composable
private fun NavigationItem(index: Int, icon: String, title: String, selected: Boolean, reduceMotion: Boolean, onClick: () -> Unit) {
    val p = LocalCamColors.current
    val duration = if (reduceMotion) 0 else 180
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val hovered by interaction.collectIsHoveredAsState()
    val focused by interaction.collectIsFocusedAsState()
    val transition = updateTransition(selected, label = "navigation-$index")
    val background by transition.animateColor(
        transitionSpec = { tween(duration, easing = FastOutSlowInEasing) }, label = "background",
    ) { if (it) p.selected else p.canvas }
    val iconColor by transition.animateColor(
        transitionSpec = { tween(duration, easing = FastOutSlowInEasing) }, label = "icon",
    ) { if (it) p.accent else p.muted }
    val textColor by transition.animateColor(
        transitionSpec = { tween(duration, easing = FastOutSlowInEasing) }, label = "text",
    ) { if (it) p.ink else p.muted }
    val indicatorWidth by transition.animateDp(
        transitionSpec = { tween(duration, easing = FastOutSlowInEasing) }, label = "indicator",
    ) { if (it) 3.dp else 0.dp }
    val overlayAlpha by animateFloatAsState(
        targetValue = when { pressed -> 0.10f; focused -> 0.06f; hovered -> 0.04f; else -> 0f },
        animationSpec = tween(if (reduceMotion) 0 else 100), label = "navigation-feedback-$index",
    )
    val scheme = COUITheme.colorScheme
    val shape = SquircleShape(COUIRoundCorner.L)
    Box(
        Modifier.fillMaxWidth().heightIn(min = 48.dp).testTag("nav:$index")
            .clip(shape).background(background)
            .selectable(
                selected = selected, role = Role.Tab, interactionSource = interaction,
                indication = null, onClick = onClick,
            )
            .border(1.dp, if (focused) scheme.focusOutline else Color.Transparent, shape),
    ) {
        Box(Modifier.matchParentSize().background(scheme.labelPrimary.copy(alpha = overlayAlpha)))
        Box(
            Modifier.align(Alignment.CenterStart).width(indicatorWidth).height(20.dp)
                .background(scheme.primary, SquircleShape(COUIRoundCorner.XS)),
        )
        Row(Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            CamIcon(icon, color = iconColor)
            Spacer(Modifier.width(12.dp))
            Text(title, style = COUITheme.textStyles.bodyM, color = textColor)
        }
    }
}
