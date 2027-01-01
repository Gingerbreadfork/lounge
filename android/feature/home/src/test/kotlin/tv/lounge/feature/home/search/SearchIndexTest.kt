package tv.lounge.feature.home.search

import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.test.junit4.v2.createComposeRule
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import tv.lounge.core.HomeSnapshot
import tv.lounge.core.Row
import tv.lounge.core.RowSize
import tv.lounge.core.Stage
import tv.lounge.core.Tile
import tv.lounge.core.TileKind
import tv.lounge.feature.home.testRow
import tv.lounge.feature.home.testSearchTitles
import tv.lounge.feature.home.testTile
import kotlinx.coroutines.CoroutineDispatcher
import kotlin.coroutines.CoroutineContext
import kotlin.random.Random
import tv.lounge.feature.home.WITHIN_MS

/** Search through words made ready once answers exactly as matching every title afresh did. */
@RunWith(RobolectricTestRunner::class)
class SearchIndexTest {
    @get:Rule val rule = createComposeRule()

    @Test
    fun theIndexFindsWhatMatchingEachTitleFound() {
        val home = variedHome()
        val index = SearchIndex(home, testSearchTitles)
        for (query in queries(home)) {
            assertEquals("for \"$query\"", reference(home, query, testSearchTitles), index.search(query))
        }
    }

    @Test
    fun aTileScoresAsItDid() {
        val home = variedHome()
        val tiles = (home.rows + home.hiddenRows).flatMap { it.tiles } + home.allApps + home.stage.strip
        for (query in queries(home)) {
            val tokens = searchWords(query)
            if (tokens.isEmpty()) continue
            for (t in tiles) {
                assertEquals("\"${t.title}\" / \"${t.subtitle}\" for \"$query\"", referenceScore(t.title, t.subtitle, tokens), matchScore(t.title, t.subtitle, tokens))
            }
        }
    }

    @Test
    fun aChineseAppIsFoundByItsInitialsOnlyWhereNamesGoByPinyin() {
        val home = home(listOf(testRow("apps", testTile("app:a", "爱奇艺"), testTile("app:b", "The Bear"))), emptyList())
        fun found(query: String, names: String) =
            SearchIndex(home, testSearchTitles.copy(names = java.util.Locale.forLanguageTag(names))).search(query).flatMap { it.tiles }.map { it.id }
        assertEquals(listOf("app:a"), found("aqy", "zh-CN"))
        assertEquals(listOf("app:b"), found("bear", "zh-CN"))
        assertEquals(emptyList<String>(), found("qy", "zh-CN") + found("aqy", "zh-TW") + found("aqy", "en"))
    }

    @Test
    fun aRandomHomeIsSearchedTheSame() {
        val random = Random(7)
        repeat(5) {
            val home = randomHome(random, 400)
            val index = SearchIndex(home, testSearchTitles)
            val queries = (1..150).map { randomQuery(random) } + home.allApps.take(40).flatMap { prefixes(it.title) }
            for (query in queries) assertEquals("for \"$query\"", reference(home, query, testSearchTitles), index.search(query))
        }
    }

    @Test
    fun anIndexMadeFromTheLastOneAnswersForTheNewHome() {
        val random = Random(11)
        val before = randomHome(random, 300)
        val first = SearchIndex(before, testSearchTitles)
        // Some tiles renamed, some gone, some new, and the rows' titles in another language.
        val changed = before.copy(
            rows = before.rows.map { row -> row.copy(tiles = row.tiles.drop(3).mapIndexed { i, t -> if (i % 5 == 0) t.copy(title = t.title + " Encore", subtitle = "S2 E1, Nouveau") else t } + testTile("new:${row.id}", "Nouvelle Vague")) },
        )
        val titles = SearchTitles(apps = "Applis", continueWatching = "Reprendre", yourApps = "Vos applis")
        val second = SearchIndex(changed, titles, first)
        for (query in queries(changed) + listOf("encore", "nouv", "s2", "nouveau", "vague")) {
            assertEquals("for \"$query\"", reference(changed, query, titles), second.search(query))
        }
        assertTrue(second.isFor(changed, titles))
        assertFalse(second.isFor(before, titles))
        assertFalse(second.isFor(changed, testSearchTitles))
    }

    @Test
    fun theScreenAnswersEachQueryAndEachNewHome() {
        val bear = testTile("app:bear", "The Bear")
        val snapshot = mutableStateOf(home(listOf(testRow("apps", bear)), emptyList()))
        val query = mutableStateOf("be")
        var shown: List<Row> = emptyList()
        rule.setContent { shown = rememberHomeResults(snapshot.value, testSearchTitles, query.value) }
        // Answered in the first frame, before the words made off the main thread are ready.
        rule.runOnIdle { assertEquals(listOf("app:bear"), shown.flatMap { it.tiles }.map { it.id }) }
        query.value = "bex"
        rule.runOnIdle { assertTrue(shown.isEmpty()) }
        query.value = ""
        rule.runOnIdle { assertTrue(shown.isEmpty()) }
        query.value = "be"
        snapshot.value = home(listOf(testRow("apps", bear, testTile("app:beat", "Beat Saber"))), emptyList())
        rule.waitForIdle()
        rule.waitUntil(WITHIN_MS) { shown.flatMap { it.tiles }.size == 2 }
        rule.runOnIdle { assertEquals(reference(snapshot.value, "be", testSearchTitles), shown) }
    }

    @Test
    fun snapshotsArrivingDuringABuildLeaveOneBuildForTheNewest() {
        val gate = Gate()
        val built = ArrayList<HomeSnapshot>()
        val homes = (1..4).map { n -> home(listOf(testRow("apps", testTile("app:$n", "Bear $n"))), emptyList()) }
        val snapshot = mutableStateOf(homes[0])
        val query = mutableStateOf("")
        var shown: List<Row> = emptyList()
        rule.setContent {
            shown = rememberHomeResults(snapshot.value, testSearchTitles, query.value, gate) { s, t, last -> built += s; SearchIndex(s, t, last) }
        }
        rule.waitForIdle()
        // The first build has started and is held; three newer homes arrive meanwhile.
        for (home in homes.drop(1)) {
            snapshot.value = home
            rule.waitForIdle()
        }
        gate.runAll()
        rule.waitForIdle()
        gate.runAll()
        rule.waitForIdle()
        assertEquals(listOf(homes[0], homes[3]), built)
        query.value = "bear"
        rule.runOnIdle { assertEquals(listOf("app:4"), shown.flatMap { it.tiles }.map { it.id }) }
        assertEquals(2, built.size)
    }

    @Test
    fun keysTypedBeforeTheFirstBuildMakeTheWordsOnce() {
        val gate = Gate()
        var made = 0
        val home = home(listOf(testRow("apps", testTile("app:bear", "The Bear"), testTile("app:beat", "Beat Saber"))), emptyList())
        val query = mutableStateOf("")
        var shown: List<Row> = emptyList()
        rule.setContent {
            shown = rememberHomeResults(home, testSearchTitles, query.value, gate) { s, t, last -> made++; SearchIndex(s, t, last) }
        }
        rule.waitForIdle()
        // Emptying the field and typing again still uses the words made for the first key.
        for (typed in listOf("b", "be", "bea", "bear", "", "b")) {
            query.value = typed
            rule.runOnIdle { assertEquals(reference(home, typed, testSearchTitles), shown) }
        }
        // Once on the main thread for the first key; the held build has not run.
        assertEquals(1, made)
        gate.runAll()
        rule.runOnIdle { assertEquals(reference(home, "b", testSearchTitles), shown) }
    }

    /** Runs what is sent to it only when told. */
    private class Gate : CoroutineDispatcher() {
        private val waiting = ArrayDeque<Runnable>()

        override fun dispatch(context: CoroutineContext, block: Runnable) {
            waiting += block
        }

        fun runAll() {
            while (waiting.isNotEmpty()) waiting.removeFirst().run()
        }
    }

    private fun home(rows: List<Row>, allApps: List<Tile>, hidden: List<Row> = emptyList(), strip: List<Tile> = emptyList()) = HomeSnapshot(
        revision = 1uL,
        generatedAtMs = 0L,
        stage = Stage(spotlights = emptyList(), strip = strip),
        rows = rows,
        hiddenRows = hidden,
        allApps = allApps,
        nowPlaying = null,
        wallpapers = emptyList(),
    )

    /** Titles in many scripts and shapes, apps shared between rows, renamed apps, and tiles that are no result. */
    private fun variedHome(): HomeSnapshot {
        val landscape = TileKind.LANDSCAPE
        val apps = listOf(
            testTile("app:netflix", "Netflix"),
            testTile("app:stan", "Stan"),
            testTile("app:store", "Google Play Store"),
            testTile("app:yt", "YouTube").copy(alsoCalled = "YouTube for Android TV"),
            testTile("app:kids", "Cartoons").copy(alsoCalled = "Pokémon TV"),
            testTile("app:search", "Search", action = "control:search"),
            testTile("app:sheet", "Lights", action = "control:sheet:lights"),
            testTile("app:none", "Nothing At All", action = ""),
            testTile("app:9", "9Now"),
            testTile("app:sbs", "SBS On Demand"),
            testTile("app:ar", "الجزيرة"),
            testTile("app:he", "חדשות 12"),
        )
        val continueRow = testRow(
            "continue",
            testTile("wn:1", "The Testaments", subtitle = "S1 E7, Jellyfin", kind = landscape),
            testTile("wn:2", "Crystal Lake", subtitle = "S5 E16, Jellyfin", kind = landscape),
            testTile("wn:3", "Grey's Anatomy", subtitle = "s02e05 · Disney+", kind = landscape),
            testTile("wn:4", "Pokémon: The Series", subtitle = "S25 E3", kind = landscape),
            testTile("notice:x", "Sign in again"),
            title = "Continue watching",
        )
        val strip = listOf(
            testTile("wn:5", "Severance", kind = landscape, provider = "tv.apple"),
            testTile("wn:2", "Crystal Lake", subtitle = "S5 E16, Jellyfin", kind = landscape, provider = "jellyfin"),
            testTile("wn:6", "No Provider", kind = landscape),
        )
        val rows = listOf(
            testRow("apps", apps[0], apps[1], apps[3], apps[5], testTile("control:inputs", "Inputs", action = "control:inputs")),
            continueRow,
            testRow(
                "films",
                testTile("f:1", "Amélie"),
                testTile("f:2", "AMELIE (Restored)"),
                testTile("f:3", "Mission: Impossible – Fallout", subtitle = "2018 · Action"),
                testTile("f:4", "M*A*S*H", subtitle = "Season 1"),
                testTile("f:5", "9-1-1", subtitle = "S7 E10"),
                testTile("f:6", "Café Society", subtitle = "Woody Allen"),
                testTile("f:7", "The Bear"),
                testTile("f:8", "Bear Grylls: Running Wild"),
                testTile("f:9", "  Spaces   Everywhere  "),
                testTile("f:10", ""),
                testTile("f:11", "...!!!"),
                testTile("f:12", "Kırmızı Oda", subtitle = "İstanbul"),
                testTile("f:13", "Straße der Lieder"),
                testTile("f:14", "進撃の巨人", subtitle = "Attack on Titan"),
                testTile("f:15", "Москва слезам не верит"),
                testTile("f:16", "Αθήνα: Ιστορία", subtitle = "Ντοκιμαντέρ"),
                testTile("f:17", "Don’t Look Up", subtitle = "Netflix"),
                testTile("f:18", "Emoji 🎬 Night"),
                testTile("wn:1", "The Testaments", subtitle = "S1 E7, Jellyfin", kind = landscape),
                title = "Films",
            ),
            testRow("notice:plugin", testTile("n:1", "Netflix needs you to sign in")),
            testRow(
                "tv",
                testTile("ch:1", "ABC News 24", subtitle = "The World Today"),
                testTile("ch:2", "SBS World Movies", subtitle = "Amélie"),
                testTile("ch:3", "7mate", subtitle = "s1e2 Bear Hunt"),
                testTile("ch:4", "Al Jazeera", subtitle = "الجزيرة مباشر"),
                title = "Live TV",
            ),
        )
        val hidden = listOf(testRow("games", testTile("g:1", "Beat Saber"), testTile("g:2", "Stardew Valley"), title = "Games"))
        return home(rows, apps, hidden, strip)
    }

    private fun queries(home: HomeSnapshot): List<String> {
        val fixed = listOf(
            "", " ", "  ", "a", "s", "b", "st", "sta", "star", "the", "the be", "the bear", "BEAR", "bear the", "be gr",
            "pokemon", "Pokémon", "POKÉMON", "poke", "greys", "grey's", "grey’s", "anatomy greys", "e16", "s1", "s5 e16", "jelly", "j",
            "café", "cafe", "CAFE soc", "amelie", "amé", "kirmizi", "KIRMIZI", "kırm", "istanbul", "strasse", "straße",
            "الجزيرة", "الجز", "مباشر", "חדשות", "12", "進撃", "巨人", "attack", "москва", "МОСК", "αθηνα", "ΑΘΉΝΑ", "ιστ",
            "9", "9 1 1", "911", "9-1", "m a s h", "mash", "mission impossible", "mission: imp", "fallout", "2018", "action",
            "-", "'", "’", "...", "xyz", "a b c", "dont", "don't look", "look up", "🎬", "emoji night", "spaces every", "you",
            "youtube for", "android", "cartoons", "pokémon tv", "lights", "search", "inputs", "nothing", "sign", "sign in",
            "severance", "sev", "no prov", "now", "on dem", "world", "the world", "w", "wo", "hunt", "s1e2", "testaments",
        )
        val fromTitles = ((home.rows + home.hiddenRows).flatMap { it.tiles } + home.allApps).flatMap { prefixes(it.title) }
        return fixed + fromTitles
    }

    private fun prefixes(title: String): List<String> =
        (1..title.length).map { title.take(it) } + listOf(title.lowercase(), title.uppercase(), title.reversed(), title.drop(title.length / 2))

    private val vocabulary = listOf(
        "The", "Bear", "Night", "of", "Pokémon", "Grey's", "Anatomy", "House", "Star", "Trek", "News", "Live", "Sport", "Cooking",
        "Show", "Season", "Café", "ÉTÉ", "Kırmızı", "Straße", "Москва", "Αθήνα", "الجزيرة", "חדשות", "進撃", "9-1-1", "M*A*S*H", "Don’t", "24",
    )

    private fun randomText(random: Random, words: Int) = (0 until words).joinToString(if (random.nextInt(4) == 0) " - " else " ") { vocabulary.random(random) }

    private fun randomHome(random: Random, size: Int): HomeSnapshot {
        val ids = (0 until size).map { "t:${random.nextInt(size * 2)}" }
        fun tile(i: Int) = testTile(
            ids[i],
            randomText(random, 1 + random.nextInt(4)),
            subtitle = when (random.nextInt(3)) {
                0 -> null
                1 -> "S${1 + random.nextInt(9)} E${1 + random.nextInt(20)}, " + randomText(random, 2)
                else -> randomText(random, 1 + random.nextInt(3))
            },
            action = if (random.nextInt(20) == 0) "control:search" else "open:${ids[i]}",
        ).let { if (random.nextInt(10) == 0) it.copy(alsoCalled = randomText(random, 2)) else it }
        val tiles = (0 until size).map(::tile)
        val chunks = tiles.chunked(size / 8)
        val rowIds = listOf("apps", "continue", "a", "b", "notice:c", "d", "e", "f", "g")
        val rows = chunks.mapIndexed { i, chunk -> Row(rowIds[i % rowIds.size], "Row $i", TileKind.LANDSCAPE, RowSize.M, null, chunk, null) }
        return home(rows.dropLast(1), allApps = tiles.shuffled(random).take(size / 4), hidden = rows.takeLast(1), strip = tiles.take(5).map { it.copy(provider = "p") })
    }

    private fun randomQuery(random: Random): String = when (random.nextInt(4)) {
        0 -> vocabulary.random(random).take(1 + random.nextInt(4))
        1 -> randomText(random, 2).lowercase().take(random.nextInt(14))
        2 -> randomText(random, 1 + random.nextInt(3)).uppercase()
        else -> (0 until random.nextInt(4)).map { "abeiostn'’-. 9é".random(random) }.joinToString("")
    }

    // Search as it was before the index: every title made plain and split for every query.

    private fun reference(snapshot: HomeSnapshot, query: String, titles: SearchTitles): List<Row> {
        val tokens = searchWords(query)
        if (tokens.isEmpty()) return emptyList()
        val home = snapshot.rows + snapshot.hiddenRows
        val apps = (home.filter { it.id == "apps" }.flatMap { it.tiles } + snapshot.allApps).distinctBy { it.id }
        val sources = buildList {
            add(Row(id = "allapps", title = titles.apps, kind = TileKind.APP_BANNER, size = RowSize.M, badge = null, tiles = apps, note = null))
            continueRow(snapshot, home.firstOrNull { it.id == "continue" }, titles)?.let(::add)
            addAll(home.filter { it.id != "apps" && it.id != "continue" && !it.id.startsWith("notice:") })
        }
        val seen = HashSet<String>()
        val found = sources.mapNotNull { row ->
            val hits = row.tiles
                .mapNotNull { t -> (referenceScore(t.title, t.subtitle, tokens) ?: t.alsoCalled?.let { own -> referenceScore(own, null, tokens) })?.takeIf { t.action.isNotEmpty() && !t.leadsAway() && seen.add(t.id) }?.let { t to it } }
                .sortedByDescending { it.second }
            if (hits.isEmpty()) null else row.copy(tiles = hits.map { it.first }) to hits.first().second
        }
        val appsLead = found.firstOrNull { it.first.id == "allapps" }?.second == 3
        return found.sortedWith(compareByDescending<Pair<Row, Int>> { appsLead && it.first.id == "allapps" }.thenByDescending { it.second }).map { it.first }
    }

    private val wordBreak = Regex("[^\\p{L}\\p{N}]+")
    private val episodeWord = Regex("[se]\\d+|s\\d+e\\d+")

    private fun referenceScore(title: String, subtitle: String?, tokens: List<String>): Int? {
        val t = plain(title)
        val titleWords = t.split(wordBreak).filter { it.isNotEmpty() }
        val lineWords = subtitle?.let { plain(it).split(wordBreak).filter { w -> w.isNotEmpty() && !episodeWord.matches(w) } }.orEmpty()
        if (t.startsWith(tokens.joinToString(" ")) || titleWords.joinToString(" ").startsWith(tokens.joinToString(" "))) return 3
        var score = 2
        for (token in tokens) {
            score = minOf(
                score,
                when {
                    titleWords.any { it.startsWith(token) } -> 2
                    t.contains(token) -> 1
                    token.length > 1 && lineWords.any { it.startsWith(token) } -> 1
                    else -> return null
                },
            )
        }
        return score
    }
}
