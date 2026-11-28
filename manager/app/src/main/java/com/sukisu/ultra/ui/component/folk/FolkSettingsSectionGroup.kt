package com.sukisu.ultra.ui.component.folk

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.unit.dp

/**
 * Convenience that composes a titled [FolkSettingsSection] with a single
 * [FolkSettingsGroup]. Use the two components directly when a section needs a
 * description, multiple groups or extra content.
 *
 * The section title is always rendered by [FolkSettingsSection], i.e. outside
 * the rounded group surface.
 */
@Composable
fun FolkSettingsSectionGroup(
    title: String,
    modifier: Modifier = Modifier,
    flat: Boolean = false,
    /**
     * Marks these rows as part of a card the caller draws: no title of their own
     * and no gap after them, so several groups can be composed into one card.
     * The work is done in one composable instead of being hoisted into the caller
     * because a group's content is built outside composition - a composable cannot
     * add rows to a scope someone else is collecting.
     */
    embedded: Boolean = false,
    highlightKey: String? = null,
    shape: Shape = FolkSettingsDimens.GroupShape,
    content: FolkSettingsGroupScope.() -> Unit,
) {
    val scope = FolkSettingsGroupScope().apply(content)
    // Avoid leaving an orphan section title behind when every item is hidden.
    if (scope.items.none { it.visible }) return

    FolkSettingsSection(
        title = if (embedded) null else title,
        modifier = modifier,
        contentPadding = if (embedded) {
            PaddingValues(0.dp)
        } else {
            PaddingValues(bottom = FolkSettingsDimens.SectionSpacing)
        },
    ) {
        FolkSettingsGroupItems(
            items = scope.items,
            flat = flat || embedded,
            highlightKey = highlightKey,
            shape = shape,
        )
    }
}
