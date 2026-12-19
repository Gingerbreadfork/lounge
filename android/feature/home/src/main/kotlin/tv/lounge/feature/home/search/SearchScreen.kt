package tv.lounge.feature.home.search

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import kotlinx.coroutines.launch
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Icon
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import androidx.tv.material3.Text
import tv.lounge.core.HomeSnapshot
import tv.lounge.core.Row as CoreRow
import tv.lounge.core.RowSize
import tv.lounge.core.TileKind
import tv.lounge.core.Tile
import tv.lounge.design.ButtonKind
import tv.lounge.design.Dimens
import tv.lounge.design.Hairline
import tv.lounge.design.LoungeButton
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.R as DesignR
import tv.lounge.feature.home.ContentRow
import tv.lounge.feature.home.PhoneTextInput
import tv.lounge.feature.home.R
import tv.lounge.feature.home.about.shown
import tv.lounge.feature.home.ask.AskLine
import tv.lounge.feature.home.isBack
import tv.lounge.feature.home.pivotSpec
import tv.lounge.feature.home.requestWhenReady
import tv.lounge.feature.home.rowHeaderHeight
import tv.lounge.feature.home.title
import tv.lounge.feature.home.trapFocus

/**
 * Search (DESIGN.md §5.5): the query in display type over ordinary rows that update per keystroke,
 * with Continue watching and Your apps before anything is typed. It searches the snapshot, best
 * matches first, and the search plugins add a row each a moment later. The keyboard's search key
 * puts the keyboard away and lands on the first result.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun SearchScreen(
    snapshot: HomeSnapshot,
    visibleState: MutableTransitionState<Boolean>,
    onTileFocused: (Tile, Rect) -> Unit,
    onTileClick: (Tile) -> Unit,
    onTileLongPress: (Tile, String, Rect, FocusRequester) -> Unit,
    onClose: () -> Unit,
    /** A query from the phone or one that was spoken, handed back through [onQueryTaken] once it is in the field. */
    pendingQuery: String? = null,
    onQueryTaken: () -> Unit = {},
    /** Whether [pendingQuery] was spoken. Focus then goes to what it found, and the keyboard stays away. */
    pendingSpoken: Boolean = false,
    /** Starts the TV listening for a query, and is told what to give focus back to. Null on a TV that cannot listen. */
    onVoice: ((FocusRequester) -> Unit)? = null,
    /** Hands what was typed to Ask AI, and is told what to give focus back to. Null while Ask AI is off. */
    onAsk: ((String, FocusRequester) -> Unit)? = null,
    /** A tile's menu sits over the screen. */
    covered: Boolean = false,
    heldTileId: () -> String? = { null },
    heldRowId: () -> String? = { null },
    /** Rows from the search plugins for a query; may take seconds. */
    searchPlugins: suspend (String) -> List<CoreRow> = { emptyList() },
    /** A change in this asks the plugins again for the same query. */
    again: Int = 0,
) {
    val colors = LoungeTheme.colors
    val motion = LoungeTheme.motion
    var field by rememberSaveable(stateSaver = TextFieldValue.Saver) { mutableStateOf(TextFieldValue(pendingQuery.orEmpty(), TextRange(pendingQuery.orEmpty().length))) }
    val query = field.text
    val fieldFocus = remember { FocusRequester() }
    val speakFocus = remember { FocusRequester() }
    val clearFocus = remember { FocusRequester() }
    val askFocus = remember { FocusRequester() }
    val openedSpoken = remember { pendingSpoken && pendingQuery != null && onVoice != null }
    // Set by a spoken query until focus has reached its first result.
    var landOnResults by remember { mutableStateOf(false) }
    var fieldFocused by remember { mutableStateOf(false) }
    var focusedRow by remember { mutableStateOf<String?>(null) }
    val lastResult = remember { LastResult() }
    val requesters = remember { HashMap<String, ArrayList<FocusRequester>>() }
    fun requester(rowId: String, index: Int): FocusRequester {
        val list = requesters.getOrPut(rowId) { ArrayList() }
        while (list.size <= index) list += FocusRequester()
        return list[index]
    }
    val leaving = !visibleState.targetState
    val interactive = rememberUpdatedState(!leaving && !covered)
    val keyboard = LocalSoftwareKeyboardController.current
    val scope = rememberCoroutineScope()

    fun setQuery(text: String) {
        field = TextFieldValue(text, TextRange(text.length))
    }

    LaunchedEffect(pendingQuery) {
        val q = pendingQuery ?: return@LaunchedEffect
        val spoken = pendingSpoken && onVoice != null
        setQuery(q)
        onQueryTaken()
        if (spoken) {
            // On the button until there is a result to land on, so OK listens again.
            landOnResults = true
            speakFocus.requestWhenReady()
        } else {
            fieldFocus.requestWhenReady()
        }
    }
    PhoneTextInput(active = !leaving && !covered) { text -> setQuery(field.text + text) }

    val rise = with(androidx.compose.ui.platform.LocalDensity.current) { 10.dp.roundToPx() }
    val titles = SearchTitles(
        apps = stringResource(R.string.search_screen_row_apps),
        continueWatching = stringResource(R.string.search_screen_row_continue),
        yourApps = stringResource(R.string.search_screen_row_your_apps),
    )
    val pane = stringResource(DesignR.string.common_search)
    val fieldName = stringResource(R.string.search_screen_field)
    val local: List<CoreRow> = remember(query, snapshot, titles) { search(snapshot, query, titles) }
    // The plugins are asked once typing pauses; their last answer stays until the next arrives.
    var fromPlugins by remember { mutableStateOf(emptyList<CoreRow>()) }
    LaunchedEffect(query, again) {
        val q = query.trim()
        if (q.length < 2) {
            fromPlugins = emptyList()
            return@LaunchedEffect
        }
        delay(PLUGIN_SEARCH_PAUSE_MS)
        fromPlugins = withContext(Dispatchers.IO) { searchPlugins(q) }
    }
    val results: List<CoreRow> = remember(local, fromPlugins, query) { mergedResults(local, fromPlugins, query) }
    val recent: List<CoreRow> = remember(snapshot, titles) { recentlyOpened(snapshot, titles) }
    val shown = if (query.isBlank()) recent else results
    // What was typed can be asked of the AI once it is more than a letter.
    val asks = onAsk != null && query.trim().length >= 2
    // Not while a menu or the listening panel sits over the screen, which holds focus then.
    LaunchedEffect(landOnResults, results.firstOrNull()?.id, covered) {
        val first = results.firstOrNull() ?: return@LaunchedEffect
        if (landOnResults && interactive.value && requester(first.id, 0).requestWhenReady()) landOnResults = false
    }

    // A result hidden or unpinned from its menu leaves the list: focus goes to its neighbour, or
    // the row that took its place, or the field.
    val shownIds = remember { arrayOf(emptyList<String>()) }
    LaunchedEffect(shown) {
        val before = shownIds[0]
        shownIds[0] = shown.map { it.id }
        val id = lastResult.tileId ?: return@LaunchedEffect
        if (!interactive.value) return@LaunchedEffect
        val row = shown.firstOrNull { it.id == lastResult.rowId }
        if (row != null && row.tiles.any { it.id == id }) return@LaunchedEffect
        val target = when {
            row != null && row.tiles.isNotEmpty() -> requester(row.id, lastResult.index.coerceIn(0, row.tiles.lastIndex))
            shown.isNotEmpty() -> requester(shown[before.indexOf(lastResult.rowId).coerceIn(0, shown.lastIndex)].id, 0)
            else -> fieldFocus
        }
        target.requestWhenReady()
    }

    AnimatedVisibility(visibleState, enter = fadeIn(motion.timed(180)), exit = fadeOut(motion.settle())) {
        Column(
            Modifier
                .fillMaxSize()
                .background(colors.velvet)
                .semantics { paneTitle = pane }
                .onPreviewKeyEvent { e ->
                    if (e.isBack() && e.type == KeyEventType.KeyUp && !fieldFocused) { onClose(); true } else false
                }
                .trapFocus(leaving)
                .focusGroup()
                .focusProperties { if (leaving) canFocus = false },
        ) {
            AnimatedVisibility(
                visibleState,
                enter = fadeIn(motion.timed(180, delayMs = 60)) + slideInVertically(motion.timed(180, delayMs = 60)) { rise },
                exit = fadeOut(motion.settle()),
            ) {
                Row(
                    Modifier.padding(start = Dimens.safeX, end = Dimens.safeX, top = Dimens.safeY).fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.Top,
                ) {
                    Column(Modifier.width(1100.dp), verticalArrangement = Arrangement.spacedBy(18.dp)) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(22.dp)) {
                            Icon(LoungeIcons.Search, contentDescription = null, tint = colors.dust, modifier = Modifier.size(40.dp))
                            Box(Modifier.weight(1f)) {
                                if (query.isEmpty()) {
                                    Text(fieldName, style = LoungeTheme.typography.displayL, color = colors.dust)
                                }
                                BasicTextField(
                                    value = field,
                                    onValueChange = { field = it },
                                    singleLine = true,
                                    textStyle = LoungeTheme.typography.displayL.copy(color = colors.limelight),
                                    cursorBrush = SolidColor(colors.houselight),
                                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                                    // The keyboard keeps Down while it is up, so its search key is the way to the results.
                                    keyboardActions = KeyboardActions(onSearch = {
                                        keyboard?.hide()
                                        val first = shown.firstOrNull()
                                        // With nothing found, the way on is to ask.
                                        scope.launch { if (first != null) requester(first.id, 0).requestWhenReady() else if (asks) askFocus.requestWhenReady() }
                                    }),
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .focusRequester(fieldFocus)
                                        .focusProperties {
                                            if (query.isNotEmpty()) right = clearFocus else if (onVoice != null) right = speakFocus
                                        }
                                        .onFocusChanged {
                                            fieldFocused = it.isFocused
                                            if (it.isFocused) {
                                                lastResult.tileId = null
                                                landOnResults = false
                                            }
                                        }
                                        .semantics { contentDescription = fieldName },
                                )
                            }
                            // Empties the field in one press and goes back to it.
                            if (query.isNotEmpty()) {
                                LoungeButton(
                                    label = stringResource(R.string.search_screen_clear),
                                    onClick = {
                                        setQuery("")
                                        scope.launch { fieldFocus.requestWhenReady() }
                                    },
                                    kind = ButtonKind.Secondary,
                                    focusRequester = clearFocus,
                                    modifier = Modifier.focusProperties {
                                        left = fieldFocus
                                        if (onVoice != null) right = speakFocus
                                    },
                                )
                            }
                            if (onVoice != null) {
                                LoungeButton(
                                    label = stringResource(DesignR.string.common_speak),
                                    onClick = { onVoice(speakFocus) },
                                    kind = ButtonKind.Secondary,
                                    icon = LoungeIcons.Mic,
                                    focusRequester = speakFocus,
                                    modifier = Modifier.focusProperties { left = if (query.isNotEmpty()) clearFocus else fieldFocus },
                                )
                            }
                        }
                        Hairline(Modifier.fillMaxWidth())
                        Text(
                            when {
                                query.isBlank() -> stringResource(if (onVoice != null) R.string.search_screen_hint_empty_voice else R.string.search_screen_hint_empty)
                                results.isEmpty() -> stringResource(R.string.search_screen_no_match, query)
                                else -> stringResource(R.string.search_screen_hint_results)
                            },
                            style = LoungeTheme.typography.meta,
                            color = colors.dust,
                        )
                    }
                }
            }
            Spacer(Modifier.height(48.dp))
            // The keyboard takes the bottom of the screen; rows scroll above it rather than behind it.
            // The focused row rests with its heading whole at the top of the list, and the last row can reach there.
            val headerPx = with(LocalDensity.current) { rowHeaderHeight().toPx() }
            CompositionLocalProvider(LocalBringIntoViewSpec provides pivotSpec(headerPx)) {
            LazyColumn(Modifier.fillMaxSize().imePadding(), contentPadding = PaddingValues(bottom = 760.dp)) {
                items(shown, key = { it.id }) { row ->
                    ContentRow(
                        row = row,
                        isFocusedRow = { focusedRow == row.id },
                        requesterFor = { index -> requester(row.id, index) },
                        onTileFocused = { tile, index, bounds ->
                            focusedRow = row.id
                            lastResult.rowId = row.id
                            lastResult.tileId = tile.id
                            lastResult.index = index
                            onTileFocused(tile, bounds)
                        },
                        onTileClick = onTileClick,
                        // A plugin's result is not on the home, so there is nothing to pin or hide.
                        onTileLongPress = { tile, bounds, fr -> if (!tile.id.startsWith("search:")) onTileLongPress(tile, row.id, bounds, fr) },
                        heldTileId = heldTileId,
                        heldRowId = heldRowId,
                        modifier = Modifier.animateItem(
                            fadeInSpec = motion.timed(120),
                            placementSpec = tween(motion.travelMs, easing = motion.travelEasing),
                            fadeOutSpec = motion.timed(90),
                        ),
                    )
                }
                // Under what was found, so results keep the first place and a question still has somewhere to go.
                if (asks && onAsk != null) {
                    item(key = "ask") {
                        AskLine(
                            stringResource(R.string.ask_search_row, query.trim()),
                            Modifier.padding(start = Dimens.safeX - 20.dp, top = 8.dp, bottom = 32.dp).width(900.dp).focusRequester(askFocus),
                            icon = LoungeIcons.Mic,
                        ) { onAsk(query.trim(), askFocus) }
                    }
                }
            }
            }
        }
    }
    LaunchedEffect(Unit) { if (!openedSpoken) fieldFocus.requestWhenReady() }
}

private const val PLUGIN_SEARCH_PAUSE_MS = 350L

/** The titles of the rows search makes itself, in the language on screen. */
internal data class SearchTitles(val apps: String, val continueWatching: String, val yourApps: String)

/** The result that last had focus; cleared when the field takes it. */
private class LastResult {
    var rowId: String? = null
    var tileId: String? = null
    var index = 0
}

/**
 * Every row the snapshot can answer from, best matches first within each, and the rows in order of
 * their best match. Your apps and every app make one row called Apps, which leads when an app's
 * name starts with what was typed. Hidden rows and hidden apps are searched too: hiding takes
 * something off the home, not out of reach.
 */
internal fun search(snapshot: HomeSnapshot, query: String, titles: SearchTitles): List<CoreRow> {
    val tokens = searchWords(query)
    if (tokens.isEmpty()) return emptyList()
    val home = snapshot.rows + snapshot.hiddenRows
    val apps = (home.filter { it.id == "apps" }.flatMap { it.tiles } + snapshot.allApps).distinctBy { it.id }
    val sources = buildList {
        add(CoreRow(id = "allapps", title = titles.apps, kind = TileKind.APP_BANNER, size = RowSize.M, badge = null, tiles = apps, note = null))
        continueRow(snapshot, home.firstOrNull { it.id == "continue" }, titles)?.let(::add)
        addAll(home.filter { it.id != "apps" && it.id != "continue" && !it.id.startsWith("notice:") })
    }
    val seen = HashSet<String>()
    val found = sources.mapNotNull { row ->
        // A tile that only opens search or another screen would lead away from the result, and
        // one that opens nothing is no result at all.
        val hits = row.tiles
            // An app the person renamed is still found by the name its maker gave it.
            .mapNotNull { t -> (matchScore(t.title, t.subtitle, tokens) ?: t.alsoCalled?.let { own -> matchScore(own, null, tokens) })?.takeIf { t.action.isNotEmpty() && !t.leadsAway() && seen.add(t.id) }?.let { t to it } }
            .sortedByDescending { it.second }
        if (hits.isEmpty()) null else row.copy(tiles = hits.map { it.first }) to hits.first().second
    }
    val appsLead = found.firstOrNull { it.first.id == "allapps" }?.second == TITLE_START
    return found.sortedWith(compareByDescending<Pair<CoreRow, Int>> { appsLead && it.first.id == "allapps" }.thenByDescending { it.second }).map { it.first }
}

private const val TITLE_START = 3
private const val WORD_START = 2
private const val ANYWHERE = 1

private val wordBreak = Regex("[^\\p{L}\\p{N}]+")
private val episodeWord = Regex("[se]\\d+|s\\d+e\\d+")
private val accents = Regex("[\\p{Mn}'’]+")

/** Lower case without accents or apostrophes, so "pokemon" finds "Pokémon" and "greys" finds "Grey's". Turkish's dotless i counts as i. */
internal fun plain(text: String): String = accents.replace(java.text.Normalizer.normalize(text.lowercase(), java.text.Normalizer.Form.NFD), "").replace('ı', 'i')

/** What was typed, as the words to look for. */
internal fun searchWords(query: String): List<String> = plain(query).split(wordBreak).filter { it.isNotEmpty() }

/**
 * How well a tile matches every word typed, or null when one matches nothing: 3 when its title
 * starts with what was typed, 2 when each word starts a word of the title, 1 when a word sits
 * inside the title or starts a word of the second line. Episode codes such as "S5" never match,
 * and a single letter never matches the second line.
 */
internal fun matchScore(title: String, subtitle: String?, tokens: List<String>): Int? {
    val t = plain(title)
    val titleWords = t.split(wordBreak).filter { it.isNotEmpty() }
    val lineWords = subtitle?.let { plain(it).split(wordBreak).filter { w -> w.isNotEmpty() && !episodeWord.matches(w) } }.orEmpty()
    if (t.startsWith(tokens.joinToString(" ")) || titleWords.joinToString(" ").startsWith(tokens.joinToString(" "))) return TITLE_START
    var score = WORD_START
    for (token in tokens) {
        score = minOf(
            score,
            when {
                titleWords.any { it.startsWith(token) } -> WORD_START
                t.contains(token) -> ANYWHERE
                token.length > 1 && lineWords.any { it.startsWith(token) } -> ANYWHERE
                else -> return null
            },
        )
    }
    return score
}

/**
 * Continue watching as one row: what the Stage strip has to continue, then the row after it, which
 * starts where the strip leaves off.
 */
private fun continueRow(snapshot: HomeSnapshot, row: CoreRow?, titles: SearchTitles): CoreRow? {
    val tiles = (snapshot.stage.strip.filter { it.provider != null } + row?.tiles.orEmpty().filter { !it.id.startsWith("notice:") }).distinctBy { it.id }
    if (tiles.isEmpty()) return null
    return CoreRow(id = "continue", title = titles.continueWatching, kind = TileKind.LANDSCAPE, size = RowSize.M, badge = null, tiles = tiles, note = null)
}

/** Before anything is typed: the head of Continue watching, then Your apps, as one row each. */
private fun recentlyOpened(snapshot: HomeSnapshot, titles: SearchTitles): List<CoreRow> {
    val out = ArrayList<CoreRow>(2)
    continueRow(snapshot, snapshot.rows.firstOrNull { it.id == "continue" }, titles)?.let {
        out += it.copy(id = "recent:continue", tiles = it.tiles.take(6))
    }
    snapshot.rows.firstOrNull { it.id == "apps" && it.tiles.any { t -> !t.id.startsWith("control:") } }?.let {
        out += it.copy(id = "recent:apps", title = titles.yourApps, tiles = it.tiles.filter { t -> !t.id.startsWith("control:") }.take(6))
    }
    return out
}

/** Whether a tile only opens search or another of Lounge's screens. A plugin's sheet is the result itself. */
internal fun Tile.leadsAway(): Boolean = action.startsWith("control:") && !action.startsWith("control:sheet:")

/**
 * What the home found, then what the plugins found beyond it. A plugin's result that is already
 * a tile among the home's results is left out, so a lamp found in its room's row is not shown
 * again under its plugin's name.
 */
internal fun mergedResults(local: List<CoreRow>, fromPlugins: List<CoreRow>, query: String = ""): List<CoreRow> {
    val found = local.flatMap { it.tiles }.mapTo(HashSet()) { it.id }
    val tokens = searchWords(query)
    val more = fromPlugins
        .filter { p -> local.none { it.id == p.id } }
        .mapNotNull { row ->
            val tiles = row.tiles
                .filter { "plugin:" + it.id.removePrefix("search:") !in found }
                // The service found each of them its own way; the closest to what was typed lead, in its order otherwise.
                .let { kept -> if (tokens.isEmpty()) kept else kept.sortedByDescending { matchScore(it.title, it.subtitle, tokens) ?: 0 } }
            if (tiles.isEmpty()) null else if (tiles == row.tiles) row else row.copy(tiles = tiles)
        }
    return local + more
}
