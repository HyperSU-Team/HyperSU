package com.sukisu.ultra.ui.component.folk

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import com.sukisu.ultra.ui.theme.tokens.FolkShape

/** How much a disabled row's tile is dimmed, matching the disabled text convention. */
private const val DisabledAlpha = 0.38f

/**
 * The leading glyph of a settings row, on its own tile.
 *
 * A bare `onSurfaceVariant` glyph drawn straight on the group surface is two
 * neighbouring tones: the icon ends up reading as a smudge rather than an object,
 * which is exactly what the settings pages looked like. The tile gives the glyph a
 * filled container and a high-contrast content colour instead - the arrangement
 * SukiSU-Nova's settings use.
 */
@Composable
fun FolkIconTile(
    icon: ImageVector,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    /** Overrides the glyph colour; the container stays the tile tone either way. */
    tint: Color? = null,
) {
    Box(
        modifier = modifier
            .size(FolkSettingsDimens.IconTileSize)
            .clip(FolkShape.Corner12)
            .background(MaterialTheme.colorScheme.secondaryContainer)
            .alpha(if (enabled) 1f else DisabledAlpha),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            imageVector = icon,
            contentDescription = null,
            tint = tint ?: MaterialTheme.colorScheme.onSecondaryContainer,
            modifier = Modifier.size(FolkSettingsDimens.IconTileGlyphSize),
        )
    }
}
