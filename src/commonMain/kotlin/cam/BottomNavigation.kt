package cam

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalFontFamilyResolver
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import cam.resources.Res
import cam.resources.misans_medium
import io.github.suqi8.coui.kmp.basic.FloatingNavigationBar
import io.github.suqi8.coui.kmp.basic.FloatingNavigationBarDefaults
import io.github.suqi8.coui.kmp.basic.FloatingNavigationBarItem
import io.github.suqi8.coui.kmp.effect.LocalMaterialBackdrop
import io.github.suqi8.coui.kmp.effect.MaterialBackdropProvider
import kotlinx.coroutines.CancellationException
import org.jetbrains.compose.resources.preloadFont

internal enum class CamPage(val icon: ImageVector, val title: String, val summary: String) {
    Import(CamNavImportIcon, "素材导入", "从存储卡到素材库，每一份文件都经过校验。"),
    Structure(CamNavStructureIcon, "存储结构", "让每次拍摄都有清晰、可追溯的位置。"),
    History(CamNavHistoryIcon, "传输记录", "查看文件级结果、校验记录与导入清单。"),
    Settings(CamNavSettingsIcon, "软件设置", "按你的相机与工作方式配置 CAM。"),
}

@Composable
internal fun BottomNavigation(selectedPage: Int, reduceMotion: Boolean, onPageSelected: (Int) -> Unit) {
    val mediumFont by preloadFont(Res.font.misans_medium, weight = FontWeight.Medium)
    val resolver = LocalFontFamilyResolver.current
    var fontRegistered by remember(resolver) { mutableStateOf(false) }
    val font = mediumFont
    LaunchedEffect(resolver, font) {
        if (font != null) {
            // COUI 底栏标签使用未指定字族的 TextStyle，先注册本地 MiSans Medium 作为中文 fallback。
            val registered = try {
                resolver.preload(FontFamily(font))
                true
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                false
            }
            fontRegistered = registered
        }
    }
    val p = LocalCamColors.current
    val itemColors = FloatingNavigationBarDefaults.itemColors(
        selectedColor = p.accent,
        unselectedColor = p.muted,
    )
    val backdrop = remember(p.canvas) {
        MaterialBackdropProvider { spec, shape ->
            // 底栏背后始终是纯色画布，模糊结果仍是同色，只需叠加官方材质的两层混色。
            Modifier.clip(shape).drawBehind {
                drawRect(p.canvas)
                drawRect(spec.layer1, blendMode = spec.mode1)
                drawRect(spec.layer2, blendMode = spec.mode2)
            }
        }
    }
    CompositionLocalProvider(LocalMaterialBackdrop provides backdrop) {
        key(fontRegistered) {
            FloatingNavigationBar(
                modifier = Modifier.fillMaxWidth(),
                materialEffect = !reduceMotion,
                defaultWindowInsetsPadding = false,
                color = p.panel,
                shadowElevation = if (p.dark) 0.dp else FloatingNavigationBarDefaults.ShadowElevation,
            ) {
                CamPage.entries.forEach { page ->
                    val index = page.ordinal
                    FloatingNavigationBarItem(
                        selected = selectedPage == index,
                        onClick = { onPageSelected(index) },
                        icon = page.icon,
                        label = page.title,
                        modifier = Modifier.testTag("nav:$index"),
                        colors = itemColors,
                    )
                }
            }
        }
    }
}
