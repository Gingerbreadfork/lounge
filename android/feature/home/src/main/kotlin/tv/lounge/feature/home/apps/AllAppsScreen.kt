package tv.lounge.feature.home.apps

import androidx.annotation.PluralsRes
import androidx.annotation.StringRes
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Icon
import androidx.tv.material3.Text
import kotlinx.coroutines.launch
import tv.lounge.core.RowSize
import tv.lounge.core.Tile
import tv.lounge.core.TileKind
import tv.lounge.design.Dimens
import tv.lounge.design.Hairline
import tv.lounge.design.Lights
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.R as DesignR
import tv.lounge.design.Swap
import tv.lounge.design.focusRim
import tv.lounge.design.glowRoom
import tv.lounge.design.sounds
import tv.lounge.platform.Prefs
import tv.lounge.feature.home.PhoneTextInput
import tv.lounge.feature.home.R
import tv.lounge.feature.home.TileView
import tv.lounge.feature.home.about.shown
import tv.lounge.feature.home.isBack
import tv.lounge.feature.home.namesLanguage
import tv.lounge.feature.home.pivotSpec
import tv.lounge.feature.home.requestWhenReady
import tv.lounge.feature.home.screensaver.words
import tv.lounge.feature.home.search.closedUp
import tv.lounge.feature.home.search.plain
import tv.lounge.feature.home.tilePress
import tv.lounge.feature.home.tileSize
import tv.lounge.feature.home.title
import tv.lounge.feature.home.trapFocus
import tv.lounge.feature.home.tv.label
import tv.lounge.feature.home.usualWidth
import java.text.Collator
import java.util.Locale

/**
 * Every app as a grid of banners (DESIGN.md §5.5), sorted A to Z, by when they were opened or by
 * when they arrived, and narrowed by typing. Up from the grid reaches the sort and the search
 * field; Left from the first column reaches the alphabet, which Up and Down scroll by and Right
 * or OK drop in from. Holding OK on an app opens the home's menu, where it can be pinned.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun AllAppsScreen(
    apps: List<Tile>,
    sort: String,
    onSetSort: (String) -> Unit,
    visibleState: MutableTransitionState<Boolean>,
    covered: Boolean,
    /** Whether a sheet that an app's menu opened is over the screen. */
    underSheet: Boolean = false,
    heldTileId: () -> String?,
    onTileClick: (Tile) -> Unit,
    onTileLongPress: (Tile, Rect, FocusRequester) -> Unit,
    onClose: () -> Unit,
) {
    val colors = LoungeTheme.colors
    val motion = LoungeTheme.motion
    val sounds = LoungeTheme.sounds
    val scope = rememberCoroutineScope()
    val leaving = !visibleState.targetState
    val gridState = rememberLazyGridState()
    val size = tileSize(TileKind.APP_BANNER, RowSize.S)

    var field by rememberSaveable(stateSaver = TextFieldValue.Saver) { mutableStateOf(TextFieldValue("")) }
    val query = field.text.trim()
    val fieldFocus = remember { FocusRequester() }
    var fieldFocused by remember { mutableStateOf(false) }
    // Typing from the phone lands in the field, so the grid never narrows under a focused tile.
    PhoneTextInput(active = !leaving && !covered) { text ->
        field = TextFieldValue(field.text + text, TextRange(field.text.length + text.length))
        fieldFocus.requestFocus()
    }
    // The order shown now; it answers the pill at once and the saved choice catches up.
    var sortNow by remember { mutableStateOf(sort) }
    LaunchedEffect(sort) { sortNow = sort }

    // The list is arranged afresh for a new order or query. An app list that changes while the
    // screen is open keeps the order on screen, so a tile never moves out from under focus.
    val language = namesLanguage()
    val names = remember(language) { nameOrder(language) }
    val byPinyin = remember(language) { Pinyin.orders(language) }
    var shown by remember { mutableStateOf(arrange(apps, sort, query, names, byPinyin)) }
    var arrangedFor by remember { mutableStateOf(Triple(sort, query, language)) }
    LaunchedEffect(apps, sortNow, query, language) {
        val asked = Triple(sortNow, query, language)
        val next = arrange(apps, sortNow, query, names, byPinyin)
        shown = if (arrangedFor != asked) next else settle(shown, next)
        arrangedFor = asked
    }
    val alphabetical = sortNow == Prefs.SORT_AZ && query.isEmpty()

    val requesters = remember { ArrayList<FocusRequester>() }
    fun requester(index: Int): FocusRequester {
        while (requesters.size <= index) requesters += FocusRequester()
        return requesters[index]
    }
    val letterRequesters = remember { HashMap<Char, FocusRequester>() }
    fun letterRequester(c: Char) = letterRequesters.getOrPut(c) { FocusRequester() }

    val rail = remember(apps, names) { railOf(apps, names, byPinyin) }
    val letters = remember(shown, byPinyin) { shown.map { letterOf(it.title, byPinyin) } }
    val firstOfLetter = remember(letters) { letters.withIndex().groupBy({ it.value }, { it.index }).mapValues { it.value.first() } }
    var focusedIndex by remember { mutableIntStateOf(-1) }
    var focusedTileId by remember { mutableStateOf<String?>(null) }
    var focusedLetter by remember { mutableStateOf<Char?>(null) }
    // The letter the grid is at, or the one chosen on the alphabet; derived, so a move along the
    // grid redraws one letter rather than the rail.
    val currentLetter by remember(letters) { derivedStateOf { focusedLetter ?: letters.getOrNull(focusedIndex) } }
    val held = rememberUpdatedState(heldTileId)
    val roomDim = remember { derivedStateOf { held.value() != null } }

    // A new order or a narrower list starts from its top.
    LaunchedEffect(sortNow, query) { gridState.scrollToItem(0) }
    /** Focus onto the app at [index], composing it first if it is off the screen. */
    suspend fun focusApp(index: Int) {
        if (shown.isEmpty()) {
            fieldFocus.requestWhenReady()
            return
        }
        val i = index.coerceIn(0, shown.lastIndex)
        gridState.scrollToItem(i)
        requester(i).requestWhenReady()
    }
    // An app that leaves the grid, as when it is uninstalled, hands focus to the tile that took
    // its place, or the last one; with nothing left, to the field.
    LaunchedEffect(shown, covered) {
        val id = focusedTileId ?: return@LaunchedEffect
        if (leaving || covered || fieldFocused || shown.any { it.id == id }) return@LaunchedEffect
        // Named first, so the way back in is open to it.
        focusedTileId = shown.getOrNull(focusedIndex.coerceIn(0, (shown.size - 1).coerceAtLeast(0)))?.id
        focusApp(focusedIndex)
    }

    // Back from a sheet that an app's menu opened, focus returns to that app, wherever it now is.
    val hidden = rememberUpdatedState(underSheet)
    var wasUnderSheet by remember { mutableStateOf(underSheet) }
    LaunchedEffect(underSheet) {
        if (wasUnderSheet && !underSheet && !leaving) {
            val index = shown.indexOfFirst { it.id == focusedTileId }.takeIf { it >= 0 } ?: focusedIndex.coerceAtLeast(0)
            if (gridState.layoutInfo.visibleItemsInfo.any { it.index == index }) requester(index).requestWhenReady() else focusApp(index)
        }
        wasUnderSheet = underSheet
    }

    val rise = with(LocalDensity.current) { 10.dp.roundToPx() }
    // The focused row sits a glow's width below the fade, so its light is never under it.
    val pivotPx = with(LocalDensity.current) { (Dimens.glowRoom * 2).toPx() }
    val allApps = stringResource(DesignR.string.common_all_apps)
    // The heading block is as tall as its words need, which larger text and a wrapped hint add to.
    var headerPx by remember { mutableIntStateOf(0) }
    val headerHeight = maxOf(HeaderHeight, with(LocalDensity.current) { headerPx.toDp() })

    AnimatedVisibility(visibleState, enter = fadeIn(motion.timed(180)), exit = fadeOut(motion.settle())) {
        Box(
            Modifier
                .fillMaxSize()
                .background(colors.velvet)
                .onPreviewKeyEvent { e ->
                    if (!e.isBack() || e.type != KeyEventType.KeyUp) return@onPreviewKeyEvent false
                    // Back takes the filter away first; the keyboard, when it is up, has already taken its own Back.
                    if (query.isNotEmpty()) field = TextFieldValue("") else onClose()
                    true
                }
                .trapFocus(leaving)
                // A focused app that leaves the list leaves focus nowhere, and it would come back in
                // at the top; the effect below puts it on the app that took its place instead.
                .focusProperties {
                    onEnter = { if (focusedTileId?.let { id -> shown.none { it.id == id } } == true) cancelFocusChange() }
                }
                .focusGroup()
                .focusProperties { if (leaving) canFocus = false }
                .semantics { paneTitle = allApps },
        ) {
            // The grid comes first so the heading paints over it: scrolled rows pass under a fade
            // rather than through the words. The keyboard covers the grid's lower rows rather than
            // resizing it, so the rows above stay where they were when it goes.
            Row(Modifier.fillMaxSize().padding(start = Dimens.safeX, end = Dimens.safeX, top = headerHeight + FadeHeight)) {
                // The alphabet: letters with apps are live, the one the grid is at glows. It only
                // means something A to Z, so it fades for the other orders and while narrowed.
                Box(Modifier.width(RailWidth)) {
                    androidx.compose.animation.AnimatedVisibility(visible = alphabetical, modifier = Modifier, enter = fadeIn(motion.timed(180)), exit = fadeOut(motion.timed(120))) {
                        // Two alphabets can be longer than the screen is tall, so the rail scrolls, and
                        // its end then stands clear of the screen's edge.
                        Column(
                            Modifier.focusGroup().verticalScroll(rememberScrollState()).padding(bottom = if (rail.size > ALPHABET.size) Dimens.safeY else 0.dp),
                            horizontalAlignment = Alignment.Start,
                        ) {
                            for (c in rail) key(c) {
                                val first = firstOfLetter[c]
                                val live = first != null && alphabetical
                                var letterFocused by remember { mutableStateOf(false) }
                                val sight = remember { BringIntoViewRequester() }
                                val current = c == currentLetter
                                LaunchedEffect(current) { if (current) sight.bringIntoView() }
                                val spoken = when {
                                    !live -> ""
                                    c == '#' -> stringResource(R.string.all_apps_screen_letter_other)
                                    else -> stringResource(R.string.all_apps_screen_letter, c.toString())
                                }
                                Box(
                                    Modifier
                                        .size(40.dp, 28.dp)
                                        .bringIntoViewRequester(sight)
                                        .then(
                                            if (live) {
                                                Modifier
                                                    .focusRequester(letterRequester(c))
                                                    .onFocusChanged {
                                                        letterFocused = it.isFocused
                                                        if (it.isFocused) {
                                                            if (focusedLetter != c) sounds?.tick()
                                                            focusedLetter = c
                                                            scope.launch { gridState.animateScrollToItem(first!!) }
                                                        }
                                                    }
                                                    .onPreviewKeyEvent { e ->
                                                        val enter = e.key == Key.DirectionRight || e.key == Key.DirectionCenter || e.key == Key.Enter || e.key == Key.NumPadEnter || e.key == Key.ButtonA
                                                        if (enter && e.type == KeyEventType.KeyDown) {
                                                            scope.launch { focusApp(first!!) }
                                                            true
                                                        } else {
                                                            false
                                                        }
                                                    }
                                                    .focusable()
                                                    .semantics { contentDescription = spoken }
                                            } else {
                                                Modifier
                                            },
                                        )
                                        .background(if (letterFocused) colors.curtainEdge else colors.velvet.copy(alpha = 0f), CircleShape)
                                        .focusRim(colors, { if (letterFocused) 1f else 0f }, 14.dp),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    Text(
                                        c.toString(),
                                        style = LoungeTheme.typography.caption,
                                        color = when {
                                            letterFocused -> colors.limelight
                                            current -> colors.houselight
                                            else -> colors.dust
                                        },
                                        textAlign = TextAlign.Center,
                                        modifier = Modifier.alpha(if (first != null) 1f else 0.3f),
                                    )
                                }
                            }
                        }
                    }
                }
                if (shown.isEmpty()) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                        Icon(LoungeIcons.Apps, contentDescription = null, tint = colors.dust, modifier = Modifier.size(32.dp))
                        Text(
                            if (query.isEmpty()) stringResource(R.string.all_apps_screen_empty) else stringResource(R.string.all_apps_screen_empty_search, query),
                            style = LoungeTheme.typography.meta,
                            color = colors.dust,
                        )
                    }
                } else {
                    // The focused row sits at the top of the grid, so moving down never hunts.
                    CompositionLocalProvider(LocalBringIntoViewSpec provides pivotSpec(pivotPx)) {
                        LazyVerticalGrid(
                            columns = GridCells.Fixed(COLUMNS),
                            state = gridState,
                            horizontalArrangement = Arrangement.spacedBy(Dimens.gutter),
                            verticalArrangement = Arrangement.spacedBy(Dimens.gutter),
                            contentPadding = PaddingValues(top = Dimens.glowRoom, bottom = 420.dp),
                            // The glow room first: inside it the grid fills the height, so a short
                            // list is not centred in the room it did not fill.
                            modifier = Modifier
                                .glowRoom()
                                .fillMaxSize()
                                .focusGroup(),
                        ) {
                            itemsIndexed(shown, key = { _, t -> t.id }) { index, tile ->
                                val heldHere = remember(tile.id) { derivedStateOf { held.value() == tile.id } }
                                val lights = remember { derivedStateOf { if (roomDim.value) Lights.Dimmed else Lights.Rested } }
                                TileView(
                                    tile = tile,
                                    kind = TileKind.APP_BANNER,
                                    size = size,
                                    lights = lights,
                                    rowName = allApps,
                                    focusRequester = requester(index),
                                    onFocused = { focused, _ ->
                                        // Under a sheet, Android can hand focus over for a moment as a row of the sheet goes.
                                        if (focused && !hidden.value) {
                                            if (focusedIndex != index) sounds?.tick()
                                            focusedIndex = index
                                            focusedTileId = tile.id
                                            focusedLetter = null
                                        }
                                    },
                                    onClick = { onTileClick(tile) },
                                    onLongPress = { bounds -> onTileLongPress(tile, bounds, requester(index)) },
                                    held = heldHere.value,
                                    // Left from the first column lands on the alphabet at this app's letter.
                                    modifier = Modifier.onPreviewKeyEvent { e ->
                                        if (alphabetical && index % COLUMNS == 0 && e.key == Key.DirectionLeft && e.type == KeyEventType.KeyDown) {
                                            letterRequester(letters[index]).requestFocus()
                                            true
                                        } else {
                                            false
                                        }
                                    },
                                )
                            }
                        }
                    }
                }
            }
            AnimatedVisibility(
                visibleState,
                enter = fadeIn(motion.timed(180, delayMs = 60)) + slideInVertically(motion.timed(180, delayMs = 60)) { rise },
                exit = fadeOut(motion.settle()),
            ) {
                Column(Modifier.fillMaxWidth()) {
                    Row(
                        Modifier.fillMaxWidth().heightIn(min = HeaderHeight).onSizeChanged { headerPx = it.height }.background(colors.velvet).padding(start = Dimens.safeX, end = Dimens.safeX, top = Dimens.safeY, bottom = 12.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.Top,
                    ) {
                        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text(allApps, style = LoungeTheme.typography.displayL, color = colors.limelight, modifier = Modifier.semantics { heading() })
                            Text(
                                modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                                text = when {
                                    apps.isEmpty() -> stringResource(R.string.all_apps_screen_nothing)
                                    query.isNotEmpty() && shown.isEmpty() -> stringResource(R.string.all_apps_screen_no_match, query)
                                    query.isNotEmpty() -> pluralStringResource(R.plurals.all_apps_screen_matching, shown.size, shown.size, apps.size, query)
                                    else -> pluralStringResource(sortLine(sortNow), apps.size, apps.size)
                                },
                                style = LoungeTheme.typography.meta,
                                color = colors.dust,
                            )
                            Text(
                                stringResource(if (alphabetical) R.string.all_apps_screen_hint_alphabet else R.string.all_apps_screen_hint),
                                style = LoungeTheme.typography.caption,
                                color = colors.dust,
                            )
                        }
                        // The sort and the search: one pill that cycles, one field that narrows.
                        Row(Modifier.padding(top = 8.dp).focusGroup(), horizontalArrangement = Arrangement.spacedBy(16.dp), verticalAlignment = Alignment.CenterVertically) {
                            SortPill(sort = sortNow, onSetSort = { s -> sounds?.tick(); sortNow = s; onSetSort(s) })
                            SearchField(
                                field = field,
                                onChange = { field = it },
                                focusRequester = fieldFocus,
                                onFocused = { fieldFocused = it },
                                // The field keeps Down for itself, so the grid is reached by hand: the app last focused, or the first.
                                onDown = { scope.launch { focusApp(shown.indexOfFirst { it.id == focusedTileId }.takeIf { it >= 0 } ?: 0) } },
                            )
                        }
                    }
                    Box(Modifier.fillMaxWidth().height(FadeHeight).background(Brush.verticalGradient(0f to colors.velvet, 1f to colors.velvet.copy(alpha = 0f))))
                }
            }
        }
    }
    LaunchedEffect(Unit) { requester(0).requestWhenReady() }
}

/** The order, as a pill: OK cycles through the three; Left and Right move on, since the field sits beside it. */
@Composable
private fun SortPill(sort: String, onSetSort: (String) -> Unit) {
    val colors = LoungeTheme.colors
    var focused by remember { mutableStateOf(false) }
    val at = SORTS.indexOf(sort).coerceAtLeast(0)
    val next = { onSetSort(SORTS[(at + 1) % SORTS.size]) }
    val spoken = stringResource(sortSpoken(sort))
    Row(
        Modifier
            .clip(RoundedCornerShape(24.dp))
            .background(if (focused) colors.curtainEdge else colors.curtain)
            .focusRim(colors, { if (focused) 1f else 0f }, 24.dp)
            .onFocusChanged { focused = it.isFocused }
            .tilePress(next, null, clickLabel = stringResource(R.string.all_apps_screen_change_order))
            .focusable()
            .semantics { role = Role.Button; contentDescription = spoken }
            .height(48.dp)
            .padding(horizontal = 18.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Icon(LoungeIcons.Rows, contentDescription = null, tint = if (focused) colors.houselight else colors.dust, modifier = Modifier.size(22.dp))
        Swap(sortLabel(sort), rise = 0.dp, shiftX = 8.dp, durationMs = 180) { label ->
            Text(stringResource(label), style = LoungeTheme.typography.title, color = colors.limelight, maxLines = 1)
        }
        // A quiet cue that OK turns it over.
        Text("\u21bb", style = LoungeTheme.typography.meta, color = if (focused) colors.houselight else colors.dust)
    }
}

/** The search field: a glyph, the typed text in `title`, and a hairline that lights with focus, inside the tiles' rim. */
@Composable
private fun SearchField(field: TextFieldValue, onChange: (TextFieldValue) -> Unit, focusRequester: FocusRequester, onFocused: (Boolean) -> Unit, onDown: () -> Unit) {
    val colors = LoungeTheme.colors
    var focused by remember { mutableStateOf(false) }
    val find = stringResource(R.string.all_apps_screen_find)
    Column(
        Modifier
            .width(440.dp)
            .focusRim(colors, { if (focused) 1f else 0f }, 8.dp)
            .onPreviewKeyEvent { e ->
                if (e.key == Key.DirectionDown && e.type == KeyEventType.KeyDown) { onDown(); true } else false
            },
    ) {
        Row(Modifier.height(48.dp).padding(horizontal = 6.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Icon(LoungeIcons.Search, contentDescription = null, tint = if (focused) colors.houselight else colors.dust, modifier = Modifier.size(24.dp))
            Box(Modifier.weight(1f)) {
                if (field.text.isEmpty()) Text(find, style = LoungeTheme.typography.title, color = colors.dust, maxLines = 1, overflow = TextOverflow.Ellipsis)
                BasicTextField(
                    value = field,
                    onValueChange = onChange,
                    singleLine = true,
                    textStyle = LoungeTheme.typography.title.copy(color = colors.limelight),
                    cursorBrush = SolidColor(colors.houselight),
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                    keyboardActions = KeyboardActions(onSearch = { onDown() }),
                    modifier = Modifier
                        .fillMaxWidth()
                        .focusRequester(focusRequester)
                        .onFocusChanged { focused = it.isFocused; onFocused(it.isFocused) }
                        .semantics { contentDescription = find },
                )
            }
        }
        Box(Modifier.fillMaxWidth().height(2.dp).background(if (focused) colors.houselight else colors.curtainEdge))
    }
}

private const val COLUMNS = 6
private val RailWidth = 72.dp
private val HeaderHeight = 196.dp
private val FadeHeight = 40.dp
private val ALPHABET: List<Char> = listOf('#') + ('A'..'Z')
private val SORTS = listOf(Prefs.SORT_AZ, Prefs.SORT_OPENED, Prefs.SORT_INSTALLED)

@StringRes
private fun sortLabel(sort: String): Int = when (sort) {
    Prefs.SORT_OPENED -> R.string.all_apps_screen_sort_opened
    Prefs.SORT_INSTALLED -> R.string.all_apps_screen_sort_installed
    else -> R.string.all_apps_screen_sort_az
}

/** The pill as a screen reader says it: the order in use and what OK does. */
@StringRes
private fun sortSpoken(sort: String): Int = when (sort) {
    Prefs.SORT_OPENED -> R.string.all_apps_screen_sorted_opened
    Prefs.SORT_INSTALLED -> R.string.all_apps_screen_sorted_installed
    else -> R.string.all_apps_screen_sorted_az
}

/** The line under the heading: how many apps, and the order they are in. */
@PluralsRes
private fun sortLine(sort: String): Int = when (sort) {
    Prefs.SORT_OPENED -> R.plurals.all_apps_screen_count_opened
    Prefs.SORT_INSTALLED -> R.plurals.all_apps_screen_count_installed
    else -> R.plurals.all_apps_screen_count_az
}

/**
 * Names in the order [language] reads them, in any case: "Équipe" sits with the Es, and "Ёлка"
 * before "Жук". Chinese goes by the letter a name files under first, so that names in either script
 * share one alphabet by pinyin, or in traditional characters stand together ahead of A.
 */
internal fun nameOrder(language: Locale = Locale.getDefault()): Comparator<String> {
    val collator = Collator.getInstance(language).apply { strength = Collator.PRIMARY }
    val byName = Comparator<String> { a, b -> collator.compare(a, b) }
    if (language.language != "zh") return byName
    val byPinyin = Pinyin.orders(language)
    return compareBy<String> { letterOf(it, byPinyin) }.then(byName)
}

/** The apps in the chosen order, narrowed to those whose name has every word typed or, [byPinyin], starts with the initials typed. */
internal fun arrange(apps: List<Tile>, sort: String, query: String, names: Comparator<String>, byPinyin: Boolean): List<Tile> {
    val words = plain(query).split(' ').filter { it.isNotEmpty() }
    val initials = if (byPinyin) Pinyin.typed(words) else null
    val matching = if (words.isEmpty()) apps else apps.filter { t ->
        val name = plain(t.title)
        val closed = closedUp(name)
        words.all { name.contains(it) || closed?.contains(it) == true } || initials != null && Pinyin.initials(t.title)?.startsWith(initials) == true
    }
    val byName = Comparator<Tile> { a, b -> names.compare(a.title, b.title) }
    return when (sort) {
        Prefs.SORT_OPENED -> matching.sortedWith(compareBy<Tile> { it.openedRank ?: Int.MAX_VALUE }.then(byName))
        Prefs.SORT_INSTALLED -> matching.sortedWith(compareBy<Tile> { it.installedRank ?: Int.MAX_VALUE }.then(byName))
        else -> matching.sortedWith(byName)
    }
}

/** [next] in the order of [prev] where they share apps, with the newcomers slotted where [next] puts them. */
private fun settle(prev: List<Tile>, next: List<Tile>): List<Tile> {
    val byId = next.associateBy { it.id }
    val out = prev.mapNotNull { byId[it.id] }.toMutableList()
    val kept = out.mapTo(HashSet()) { it.id }
    next.forEachIndexed { i, t -> if (t.id !in kept) out.add(i.coerceAtMost(out.size), t) }
    return out
}

/**
 * The rail entry a title files under: its first letter, Latin or Cyrillic, with any accent taken
 * off, or # for anything else. Without its accent Ё is Е and Й is И. [byPinyin], a Chinese
 * character files under the letter its pinyin starts with.
 */
internal fun letterOf(title: String, byPinyin: Boolean = false): Char {
    val name = usualWidth(title).trim()
    val first = name.firstOrNull() ?: return '#'
    if (byPinyin) Pinyin.letterOf(name)?.let { return it }
    val plain = java.text.Normalizer.normalize(first.toString(), java.text.Normalizer.Form.NFD).firstOrNull()?.uppercaseChar() ?: '#'
    return if (plain in 'A'..'Z' || Character.UnicodeScript.of(plain.code) == Character.UnicodeScript.CYRILLIC) plain else '#'
}

/**
 * The letters down the rail: the Latin alphabet, or once an app's name is in Cyrillic, only the
 * letters that [apps] begin with, in the order [names] puts them.
 */
internal fun railOf(apps: List<Tile>, names: Comparator<String>, byPinyin: Boolean = false): List<Char> {
    val begun = apps.mapTo(HashSet()) { letterOf(it.title, byPinyin) }
    return if (ALPHABET.containsAll(begun)) ALPHABET else begun.sortedWith(compareBy(names) { it.toString() })
}
