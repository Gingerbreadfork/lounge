package tv.lounge.feature.home

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Text
import coil3.compose.AsyncImage
import kotlinx.coroutines.launch
import tv.lounge.core.ItemRef
import tv.lounge.core.RowInfo
import tv.lounge.core.SourceInfo
import tv.lounge.design.Hairline
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.R as DesignR
import tv.lounge.design.sounds
import tv.lounge.feature.home.sheets.LocalSheetBack
import tv.lounge.feature.home.sheets.SheetFootnote
import tv.lounge.feature.home.sheets.SheetGroup
import tv.lounge.feature.home.sheets.SheetHeading
import tv.lounge.feature.home.sheets.SheetRow

/**
 * The row editor: every row the home could show, top to bottom, with what each holds, and under
 * them the tiles hidden from every row and where Continue watching comes from. OK shows or hides
 * a row or a source; holding OK picks a row up, Up and Down move it, OK sets it down. [rows],
 * [hidden] and [sources] are null until read.
 */
@Composable
fun RowsSheet(
    rows: List<RowInfo>?,
    hidden: List<ItemRef>?,
    sources: List<SourceInfo>?,
    onToggle: (RowInfo) -> Unit,
    onMove: (RowInfo, Int) -> Unit,
    onResetOrder: () -> Unit,
    onShowItem: (ItemRef) -> Unit,
    onToggleSource: (SourceInfo) -> Unit,
    firstFocus: FocusRequester,
) {
    val colors = LoungeTheme.colors
    val sounds = LoungeTheme.sounds
    val scope = rememberCoroutineScope()
    var moving by remember { mutableStateOf<String?>(null) }
    // One requester per row and per hidden item, by id, so focus can be asked back after a move
    // or a removal whatever the list looks like then.
    val requesters = remember { HashMap<String, FocusRequester>() }
    fun requesterFor(id: String) = requesters.getOrPut(id) { FocusRequester() }
    val resetFocus = remember { FocusRequester() }
    var confirmReset by remember { mutableStateOf(false) }
    var resetDone by remember { mutableStateOf(false) }
    // While a row is picked up, Back sets it down rather than closing the sheet.
    val sheetBack = LocalSheetBack.current
    DisposableEffect(moving != null) {
        val mine = { sounds?.close(); moving = null; true }
        if (moving != null) sheetBack.handler = mine
        onDispose { if (sheetBack.handler === mine) sheetBack.handler = null }
    }

    SheetHeading(stringResource(R.string.rows_sheet_title), stringResource(R.string.rows_sheet_subtitle))
    when {
        rows == null -> Text(stringResource(R.string.rows_sheet_loading), style = LoungeTheme.typography.meta, color = colors.dust)
        else -> Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            rows.forEachIndexed { i, row ->
                key(row.id) {
                    val isMoving = moving == row.id
                    val own = requesterFor(row.id)
                    val inView = remember { BringIntoViewRequester() }
                    val focusedNow = remember { booleanArrayOf(false) }
                    SheetRow(
                        icon = rowIcon(row.id),
                        title = row.title,
                        subtitle = row.detail,
                        value = stringResource(
                            when {
                                isMoving -> R.string.rows_sheet_moving
                                !row.shown -> DesignR.string.common_hidden
                                row.count == 0u -> R.string.rows_sheet_empty
                                else -> R.string.rows_sheet_shown
                            },
                        ),
                        accent = when {
                            isMoving -> colors.houselight
                            row.shown && row.count > 0u -> colors.signal
                            else -> colors.dust
                        },
                        onClick = {
                            if (isMoving) {
                                sounds?.close()
                                moving = null
                            } else {
                                sounds?.tick()
                                onToggle(row)
                            }
                        },
                        onLongClick = {
                            sounds?.open()
                            moving = if (isMoving) null else row.id
                        },
                        onCycle = if (isMoving) null else { _ -> sounds?.tick(); onToggle(row) },
                        focusRequester = if (i == 0) firstFocus else null,
                        modifier = Modifier
                            .focusRequester(own)
                            .bringIntoViewRequester(inView)
                            .onFocusChanged {
                                focusedNow[0] = it.hasFocus
                                // A row set down elsewhere stops moving, once the frame has settled
                                // and focus has not come straight back to it.
                                if (!it.hasFocus && isMoving) {
                                    scope.launch {
                                        withFrameNanos { }
                                        if (moving == row.id && !focusedNow[0]) moving = null
                                    }
                                }
                            }
                            .onPreviewKeyEvent { e ->
                                if (!isMoving || e.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
                                val to = when (e.key) {
                                    Key.DirectionUp -> i - 1
                                    Key.DirectionDown -> i + 1
                                    else -> return@onPreviewKeyEvent false
                                }
                                if (to in rows.indices) {
                                    sounds?.tick()
                                    resetDone = false
                                    onMove(row, to)
                                    // The node moves with its key; asked again after the frame in case focus did not follow.
                                    scope.launch {
                                        withFrameNanos { }
                                        own.requestWhenReady()
                                        // Focus never left the row, so nothing else scrolls the sheet after it.
                                        // A frame on, the row is laid out in its new place.
                                        withFrameNanos { }
                                        inView.bringIntoView()
                                    }
                                }
                                true
                            },
                    )
                }
            }
            Spacer(Modifier.height(8.dp))
            // The order cannot be had back, so it asks once more first; moving away takes the question back.
            SheetRow(
                icon = LoungeIcons.Refresh,
                title = stringResource(if (confirmReset) R.string.rows_sheet_reset_confirm else R.string.rows_sheet_reset),
                titleColor = if (confirmReset) colors.ember else colors.limelight,
                subtitle = stringResource(if (resetDone) R.string.rows_sheet_reset_done else R.string.rows_sheet_reset_keeps),
                modifier = Modifier.onFocusChanged { if (!it.isFocused) confirmReset = false },
                onClick = {
                    if (!confirmReset) {
                        confirmReset = true
                    } else {
                        sounds?.tick()
                        moving = null
                        confirmReset = false
                        resetDone = true
                        onResetOrder()
                    }
                },
                focusRequester = resetFocus,
            )
        }
    }

    Spacer(Modifier.height(24.dp))
    Hairline(Modifier.fillMaxWidth())
    SheetGroup(stringResource(R.string.rows_sheet_hidden_group))
    when {
        hidden == null -> Unit
        hidden.isEmpty() -> Text(stringResource(R.string.rows_sheet_hidden_none), style = LoungeTheme.typography.meta, color = colors.dust)
        else -> Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            hidden.forEachIndexed { i, item ->
                key(item.id) {
                    SheetRow(
                        icon = if (item.iconPath == null) LoungeIcons.Hide else null,
                        leading = item.iconPath?.let { path ->
                            { AsyncImage(model = path, contentDescription = null, contentScale = ContentScale.Fit, modifier = Modifier.size(28.dp).clip(RoundedCornerShape(7.dp))) }
                        },
                        title = item.title,
                        value = stringResource(DesignR.string.common_show),
                        onClick = {
                            sounds?.tick()
                            // The row goes at once, so focus moves to its neighbour, or back up to the reset row.
                            val next = hidden.getOrNull(i + 1) ?: hidden.getOrNull(i - 1)
                            onShowItem(item)
                            scope.launch {
                                withFrameNanos { }
                                (next?.let { requesterFor(it.id) } ?: resetFocus).requestWhenReady()
                            }
                        },
                        focusRequester = requesterFor(item.id),
                    )
                }
            }
        }
    }
    Spacer(Modifier.height(24.dp))
    SheetGroup(stringResource(R.string.rows_sheet_continue_group))
    when {
        sources == null -> Unit
        sources.isEmpty() -> Text(stringResource(R.string.rows_sheet_continue_none), style = LoungeTheme.typography.meta, color = colors.dust)
        else -> Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            sources.forEachIndexed { i, source ->
                key(source.id) {
                    SheetRow(
                        icon = if (source.iconPath == null) LoungeIcons.Play else null,
                        leading = source.iconPath?.let { path ->
                            { AsyncImage(model = path, contentDescription = null, contentScale = ContentScale.Fit, modifier = Modifier.size(28.dp).clip(RoundedCornerShape(7.dp))) }
                        },
                        title = source.title,
                        subtitle = when (source.count) {
                            0u -> stringResource(R.string.rows_sheet_source_nothing)
                            else -> pluralStringResource(R.plurals.rows_sheet_source_titles, source.count.toInt(), source.count.toInt())
                        },
                        value = stringResource(if (source.shown) R.string.rows_sheet_shown else DesignR.string.common_hidden),
                        accent = if (source.shown && source.count > 0u) colors.signal else colors.dust,
                        onClick = {
                            sounds?.tick()
                            // One that brings nothing leaves the list once it is shown again, so
                            // focus moves to its neighbour, or back up to the reset row.
                            val leaving = !source.shown && source.count == 0u
                            val next = sources.getOrNull(i + 1) ?: sources.getOrNull(i - 1)
                            onToggleSource(source)
                            if (leaving) {
                                scope.launch {
                                    withFrameNanos { }
                                    (next?.let { requesterFor("from:${it.id}") } ?: resetFocus).requestWhenReady()
                                }
                            }
                        },
                        onCycle = if (!source.shown && source.count == 0u) null else { _ -> sounds?.tick(); onToggleSource(source) },
                        focusRequester = requesterFor("from:${source.id}"),
                    )
                }
            }
        }
    }
    SheetFootnote(stringResource(R.string.rows_sheet_footnote), stringResource(R.string.rows_sheet_footnote_channels))
    // The list can arrive after the sheet's own request for focus has given up.
    LaunchedEffect(rows != null) { if (!rows.isNullOrEmpty()) firstFocus.requestWhenReady() }
}

/** The glyph a row carries in the editor, by what it holds. */
private fun rowIcon(rowId: String) = when {
    rowId == "continue" -> LoungeIcons.Play
    rowId == "games" -> LoungeIcons.Controller
    rowId == "live" -> LoungeIcons.Tv
    rowId == "tvcontrols" -> LoungeIcons.Hdmi
    rowId.startsWith("channel:") -> LoungeIcons.Guide
    rowId.startsWith("plugin:") -> LoungeIcons.Rows
    else -> LoungeIcons.Apps
}
