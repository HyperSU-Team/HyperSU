package com.sukisu.ultra.ui.theme

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

/**
 * 模块卡片横幅底部渐变收尾的颜色。
 *
 * 必须**恰好**是卡片自己的底色（`ModuleFolk.ModuleItem` 的 `surfaceContainerHigh`），否则渐变
 * 会在卡片下沿留一条色带。不要换成按明暗/动态取色的分支，也不要换成 `surface`：壁纸模式下
 * `adaptColorScheme` 会给 `surface` 加 alpha，渐变终点就成了半透明，图片会从卡片底部透出来；
 * 而明暗分支取的是系统主题，不是应用自己选的那个。这个角色在四种组合下都不透明。
 */
@Composable
fun bannerFadeColor(): Color = MaterialTheme.colorScheme.surfaceContainerHigh
