package tv.lounge.feature.home.search

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.withContext
import kotlin.coroutines.CoroutineContext
import tv.lounge.core.HomeSnapshot
import tv.lounge.core.Row as CoreRow
import tv.lounge.core.RowSize
import tv.lounge.core.Tile
import tv.lounge.core.TileKind
import tv.lounge.feature.home.apps.Pinyin
import tv.lounge.feature.home.hasSpaceless
import tv.lounge.feature.home.isSpaceless

/**
 * What the home has for [query]. The home's words are made ready off the main thread, one build
 * at a time and each from the last, always for the newest snapshot; the last ones made answer
 * until the next are ready.
 */
@Composable
internal fun rememberHomeResults(
    snapshot: HomeSnapshot,
    titles: SearchTitles,
    query: String,
    building: CoroutineContext = Dispatchers.Default,
    make: (HomeSnapshot, SearchTitles, SearchIndex?) -> SearchIndex = ::SearchIndex,
): List<CoreRow> {
    val held = remember { mutableStateOf<SearchIndex?>(null) }
    val latest = rememberUpdatedState(snapshot to titles)
    LaunchedEffect(held) {
        // Collected, not collectLatest, so a started build always finishes and the newest snapshot is taken next.
        snapshotFlow { latest.value }.conflate().collect { (s, t) ->
            val last = held.value
            if (last != null && last.isFor(s, t)) return@collect
            val made = withContext(building) { make(s, t, last) }
            // One made for a query in the meantime is for a snapshot at least as new.
            if (held.value === last) held.value = made
        }
    }
    val ready = held.value
    val blank = searchWords(query).isEmpty()
    // Nothing is ready yet, as when search opens with a query: the words are made here, once.
    val index = remember(ready, blank) { if (ready != null || blank) ready else make(snapshot, titles, null) }
    if (index !== ready) SideEffect { held.value = index }
    return remember(query, index) { index?.search(query).orEmpty() }
}

/**
 * The rows search answers from, each tile's words made ready once so that a keystroke only
 * compares. Text [previous] already worked out is taken from it.
 */
internal class SearchIndex(private val snapshot: HomeSnapshot, private val titles: SearchTitles, previous: SearchIndex? = null) {
    private val rows: List<CoreRow>
    private val entries: List<Array<Entry>>
    private val texts = HashMap<String, Words>()
    private val lines = HashMap<String, Words>()

    init {
        rows = sources(snapshot, titles)
        val oldTexts = previous?.texts.orEmpty()
        val oldLines = previous?.lines.orEmpty()
        fun text(s: String) = texts.getOrPut(s) { oldTexts[s] ?: Words.of(s) }
        fun line(s: String) = lines.getOrPut(s) { oldLines[s] ?: Words.ofLine(s) }
        val byPinyin = Pinyin.orders(titles.names)
        entries = rows.map { row ->
            // A tile that only opens search or another screen would lead away from the result, and
            // one that opens nothing is no result at all.
            row.tiles.filter { t -> t.action.isNotEmpty() && !t.leadsAway() }
                .map { t -> Entry(t, text(t.title), t.subtitle?.let(::line), t.alsoCalled?.let(::text), if (byPinyin && row.id == "allapps") Pinyin.initials(t.title) else null) }
                .toTypedArray()
        }
    }

    /** Whether this was made from this very snapshot and these titles. */
    fun isFor(snapshot: HomeSnapshot, titles: SearchTitles): Boolean = this.snapshot === snapshot && this.titles == titles

    /** The rows that match [query], best first, as the top-level `search` describes. */
    fun search(query: String): List<CoreRow> {
        val tokens = searchWords(query)
        if (tokens.isEmpty()) return emptyList()
        val typed = tokens.joinToString(" ")
        val asInitials = Pinyin.typed(tokens)
        val seen = HashSet<String>()
        val found = ArrayList<Pair<CoreRow, Int>>()
        for (i in rows.indices) {
            val hits = ArrayList<Pair<Tile, Int>>()
            for (e in entries[i]) {
                // An app the person renamed is still found by the name its maker gave it.
                val score = e.title.score(e.line, tokens, typed) ?: e.own?.score(null, tokens, typed) ?: TITLE_START.takeIf { asInitials != null && e.initials?.startsWith(asInitials) == true } ?: continue
                if (seen.add(e.tile.id)) hits += e.tile to score
            }
            if (hits.isEmpty()) continue
            hits.sortByDescending { it.second }
            found += rows[i].copy(tiles = hits.map { it.first }) to hits[0].second
        }
        val appsLead = found.firstOrNull { it.first.id == "allapps" }?.second == TITLE_START
        return found.sortedWith(compareByDescending<Pair<CoreRow, Int>> { appsLead && it.first.id == "allapps" }.thenByDescending { it.second }).map { it.first }
    }

    private class Entry(val tile: Tile, val title: Words, val line: Words?, val own: Words?, val initials: String?)
}

/**
 * Every row search looks in: Your apps and every app as one row called Apps, then Continue
 * watching, then the rest of the home, hidden rows included.
 */
private fun sources(snapshot: HomeSnapshot, titles: SearchTitles): List<CoreRow> {
    val home = snapshot.rows + snapshot.hiddenRows
    val apps = (home.filter { it.id == "apps" }.flatMap { it.tiles } + snapshot.allApps).distinctBy { it.id }
    return buildList {
        add(CoreRow(id = "allapps", title = titles.apps, kind = TileKind.APP_BANNER, size = RowSize.M, badge = null, tiles = apps, note = null))
        continueRow(snapshot, home.firstOrNull { it.id == "continue" }, titles)?.let(::add)
        addAll(home.filter { it.id != "apps" && it.id != "continue" && !it.id.startsWith("notice:") })
    }
}

/**
 * [plain] without the spaces beside letters whose script has none, so "流浪地球2" finds "流浪地球 2".
 * Null where it has no such letter.
 */
internal fun closedUp(plain: String): String? {
    if (!plain.hasSpaceless()) return null
    return plain.filterIndexed { i, c -> c != ' ' || i == 0 || i == plain.lastIndex || !isSpaceless(plain[i - 1].code) && !isSpaceless(plain[i + 1].code) }
}

private const val TITLE_START = 3
private const val WORD_START = 2
private const val ANYWHERE = 1

/**
 * A text as search compares it: [plain] of it, and its words joined by single spaces with the
 * place each starts. A word starts with a token exactly when [joined] does at that place, since
 * a token holds no space.
 */
internal class Words private constructor(private val plain: String, private val joined: String, private val starts: IntArray) {
    /** [joined] without the spaces beside letters whose script has none, or null where it has no such letter. */
    private val closed: String? = closedUp(joined)

    private fun anyStartsWith(token: String): Boolean {
        for (s in starts) if (joined.startsWith(token, s)) return true
        return false
    }

    /** Whether [token], written without spaces, is anywhere in this. */
    private fun holds(token: String): Boolean = closed != null && token.hasSpaceless() && closed.contains(token)

    /** As [matchScore] describes, with this as the title and [line] as the second line. [typed] is [tokens] joined by spaces. */
    fun score(line: Words?, tokens: List<String>, typed: String): Int? {
        if (plain.startsWith(typed) || joined.startsWith(typed) || closed?.startsWith(typed) == true) return TITLE_START
        var score = WORD_START
        for (token in tokens) {
            score = minOf(
                score,
                when {
                    anyStartsWith(token) -> WORD_START
                    plain.contains(token) || closed?.contains(token) == true -> ANYWHERE
                    token.length > 1 && line != null && (line.anyStartsWith(token) || line.holds(token)) -> ANYWHERE
                    else -> return null
                },
            )
        }
        return score
    }

    companion object {
        private val episodeWord = Regex("[se]\\d+|s\\d+e\\d+")

        fun of(text: String): Words = plain(text).let { make(it, wordsOf(it), keepPlain = true) }

        /** A second line, whose plain form is never needed and whose episode codes are left out. */
        fun ofLine(text: String): Words = plain(text).let { make(it, wordsOf(it).filter { w -> !episodeWord.matches(w) }, keepPlain = false) }

        private fun make(plain: String, words: List<String>, keepPlain: Boolean): Words {
            val starts = IntArray(words.size)
            var at = 0
            for (i in words.indices) {
                starts[i] = at
                at += words[i].length + 1
            }
            val joined = words.joinToString(" ").let { if (it == plain) plain else it }
            return Words(if (keepPlain) plain else joined, joined, starts)
        }
    }
}
