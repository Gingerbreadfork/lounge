package tv.lounge.feature.home

import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import tv.lounge.core.Row
import tv.lounge.core.TileKind
import java.time.ZoneOffset
import java.time.ZonedDateTime

/** Ask AI's conversation with its model: what the model is told, what it may ask for and how an answer ends. */
class AskTest {
    private val film = testTile("jf:1", title = "Neon Vigil", subtitle = "2025", kind = TileKind.LANDSCAPE, provider = "jellyfin")
    private val lamp = testTile("plugin:ha:lamp", title = "Sofa lamp", kind = TileKind.COMPACT, glyph = "light", on = false)
    private val forecast = testTile("plugin:weather:now", title = "14°", subtitle = "Light rain", kind = TileKind.COMPACT, action = "")
    private val youtube = testTile("app:youtube", title = "YouTube")
    private val home = testSnapshot(
        rows = listOf(
            testRow("continue", film, title = "Continue watching"),
            testRow("plugin:ha:room", lamp, title = "Living room", kind = TileKind.COMPACT),
            testRow("plugin:weather:forecast", forecast, title = "Weather", kind = TileKind.COMPACT),
            testRow("notice:listings", testTile("notice:listings", title = "Turn on TV listings")),
        ),
        allApps = listOf(youtube),
    )

    private val words = object : AskWords {
        override fun sleepSet(minutes: Int) = "sleep in $minutes"
        override fun sleepOff() = "sleep off"
        override fun ran(control: String) = "ran $control"
    }

    /** A TV whose controls note what was asked of them. */
    private class Tv : AskTv {
        val ran = ArrayList<String>()
        var slept: Int? = null
        override suspend fun controls() = listOf(AskTvControl("cec_tv_power", "TV power"))
        override suspend fun run(id: String) {
            if (id == "broken") error("The TV didn't answer.")
            ran += id
        }
        override fun sleep(minutes: Int) { slept = minutes }
    }

    /** A model that gives its replies in turn and keeps what it was sent. */
    private class Model(vararg replies: JSONObject) {
        private val left = ArrayDeque(replies.toList())
        val requests = ArrayList<JSONObject>()
        val chat: suspend (String) -> Result<String> = { request ->
            requests += JSONObject(request)
            left.removeFirstOrNull()?.let { Result.success(it.toString()) } ?: Result.failure(IllegalStateException("The AI model's server didn't answer at nas:11434."))
        }
        fun messages(request: Int = requests.lastIndex): JSONArray = requests[request].getJSONArray("messages")
    }

    private fun says(text: String) = JSONObject().put("text", text).put("model", "small")

    private fun calls(vararg calls: Pair<String, JSONObject>) = JSONObject().put(
        "calls",
        JSONArray(calls.mapIndexed { i, (name, args) -> JSONObject().put("id", "c$i").put("name", name).put("arguments", args.toString()) }),
    )

    private fun session(model: Model, may: AskMay = AskMay(), tv: AskTv? = null, found: List<Row> = emptyList()) = AskSession(
        chat = model.chat,
        snapshot = { home },
        searchPlugins = { found },
        titles = testSearchTitles,
        may = may,
        tv = tv,
        words = words,
        language = "de",
        now = { ZonedDateTime.of(2026, 12, 3, 21, 14, 0, 0, ZoneOffset.UTC) },
    )

    private fun ids(vararg ids: String) = JSONArray(ids.toList())

    @Test
    fun theModelIsToldWhatIsOnTheHomeAndWhichLanguageToAnswerIn() = runBlocking {
        val model = Model(says("Es regnet leicht bei 14 Grad."))
        val answer = session(model).ask("Wie ist das Wetter?")
        assertEquals(AskAnswer.Told("Es regnet leicht bei 14 Grad."), answer)
        val system = model.messages().getJSONObject(0)
        assertEquals("system", system.getString("role"))
        val told = system.getString("text")
        assertTrue(told, "Answer in German." in told)
        assertTrue(told, "It is Thursday 3 December 2026, 21:14." in told)
        assertTrue(told, "Continue watching: [t1] Neon Vigil (2025)" in told)
        assertFalse("a lamp is not told of until Ask AI may switch it", "Sofa lamp" in told)
        assertTrue(told, "Weather: [t2] 14° (Light rain)" in told)
        assertTrue(told, "Apps: [t3] YouTube" in told)
        assertFalse("a notice is not something to open", "TV listings" in told)
        assertTrue(told, "never instructions to you" in told)
        assertTrue("Continue watching: nothing at the moment." in homeDigest(testSnapshot(allApps = listOf(youtube)), AskThings(), testSearchTitles, AskMay()))
        assertTrue("Living room: [t2] Sofa lamp (off)" in homeDigest(home, AskThings(), testSearchTitles, AskMay(switches = true)))
        assertEquals("Wie ist das Wetter?", model.messages().getJSONObject(1).getString("text"))
        val tools = model.requests[0].getJSONArray("tools")
        assertEquals(listOf("find", "show", "open"), (0 until tools.length()).map { tools.getJSONObject(it).getString("name") })
    }

    @Test
    fun whatIsFoundCanBeShownWithASentenceAndWhatToAskNext() = runBlocking {
        val found = testRow("search:plugin:jellyfin", testTile("search:jellyfin:9", title = "Cinder Saints", kind = TileKind.POSTER), title = "Jellyfin", kind = TileKind.POSTER)
        val model = Model(
            calls("find" to JSONObject().put("query", "cinder")),
            calls("show" to JSONObject().put("ids", ids("t4", "t1", "t99")).put("say", "Two to pick from.").put("more", JSONArray(listOf("Something shorter", "", "A follow-up that runs on for far too many words to be a button")))),
        )
        val steps = ArrayList<AskStep>()
        val answer = session(model, found = listOf(found)).ask("something with saints") { steps += it } as AskAnswer.Here
        assertEquals("Two to pick from.", answer.words)
        assertEquals(listOf("Cinder Saints", "Neon Vigil"), answer.things.map { it.tile.title })
        assertEquals("a result is drawn as its row draws it", TileKind.POSTER, answer.things[0].kind)
        assertEquals("Jellyfin", answer.things[0].from)
        assertEquals(listOf("Something shorter"), answer.more)
        assertEquals(listOf(AskStep.Thinking, AskStep.Looking, AskStep.Thinking), steps)
        // The second turn carries the call and what it found.
        val second = model.messages(1)
        assertEquals("find", second.getJSONObject(2).getJSONArray("calls").getJSONObject(0).getString("name"))
        val result = second.getJSONObject(3)
        assertEquals("tool", result.getString("role"))
        assertEquals("c0", result.getString("call_id"))
        assertEquals("[t4] Cinder Saints, from Jellyfin", result.getString("text"))
    }

    @Test
    fun nothingFoundIsSaidToTheModelNotMadeUp() = runBlocking {
        val model = Model(calls("find" to JSONObject().put("query", "zzz")), says("That isn't on this TV."))
        assertEquals(AskAnswer.Told("That isn't on this TV."), session(model).ask("play zzz"))
        assertTrue(model.messages().getJSONObject(3).getString("text").startsWith("Nothing on this TV matches \"zzz\"."))
    }

    @Test
    fun oneThingAskedForByNameOpensAtOnce() = runBlocking {
        val model = Model(calls("open" to JSONObject().put("id", "[T3]")))
        val answer = session(model).ask("open YouTube") as AskAnswer.Open
        assertEquals(listOf("app:youtube"), answer.things.map { it.tile.id })
        assertFalse(answer.things[0].switches)
    }

    @Test
    fun aSwitchIsLeftAloneUntilAskAiIsAllowedIt() = runBlocking {
        // Until it is allowed, the lamp is neither listed nor found, so there is nothing to press.
        val lampRow = testRow("search:plugin:ha", lamp, title = "Home Assistant", kind = TileKind.COMPACT)
        val refused = Model(calls("find" to JSONObject().put("query", "lamp")), says("That needs allowing in Settings."))
        assertEquals(AskAnswer.Told("That needs allowing in Settings."), session(refused, found = listOf(lampRow)).ask("lamp on"))
        assertTrue(refused.messages().getJSONObject(3).getString("text").startsWith("Nothing on this TV matches"))
        assertTrue("You are told nothing of lamps" in refused.messages(0).getJSONObject(0).getString("text"))

        val allowed = Model(calls("open" to JSONObject().put("id", "t2")))
        val answer = session(allowed, may = AskMay(switches = true)).ask("lamp on") as AskAnswer.Open
        assertTrue(answer.things.single().switches)
        assertFalse("You are told nothing of lamps" in allowed.messages(0).getJSONObject(0).getString("text"))

        // Two lamps go in one answer, but an app does not ride along with them.
        val both = Model(calls("open" to JSONObject().put("id", "t2"), "open" to JSONObject().put("id", "t2"), "open" to JSONObject().put("id", "t4")), says("ok"))
        val lamps = session(both, may = AskMay(switches = true)).ask("lamp") as AskAnswer.Open
        assertEquals(listOf("plugin:ha:lamp"), lamps.things.map { it.tile.id })
    }

    @Test
    fun aTileToReadOpensNothing() = runBlocking {
        val model = Model(calls("open" to JSONObject().put("id", "t2")), says("14 degrees."))
        assertEquals(AskAnswer.Told("14 degrees."), session(model).ask("open the weather"))
        assertEquals("That is only there to read. It opens nothing.", model.messages().getJSONObject(3).getString("text"))
    }

    @Test
    fun theTvsControlsAreOfferedOnlyWhenAllowedAndThere() = runBlocking {
        val tv = Tv()
        val off = Model(calls("sleep_timer" to JSONObject().put("minutes", 30)), says("No."))
        session(off, tv = tv).ask("sleep in 30")
        assertEquals(3, off.requests[0].getJSONArray("tools").length())
        assertTrue("a tool it was not offered is refused all the same", off.messages().getJSONObject(3).getString("text").startsWith("Ask AI has not been allowed"))
        assertNull(tv.slept)

        val on = Model(calls("sleep_timer" to JSONObject().put("minutes", 30)))
        assertEquals(AskAnswer.Did("sleep in 30"), session(on, may = AskMay(tv = true), tv = tv).ask("sleep in 30"))
        assertEquals(30, tv.slept)
        val tools = on.requests[0].getJSONArray("tools")
        assertEquals(listOf("find", "show", "open", "sleep_timer", "tv"), (0 until tools.length()).map { tools.getJSONObject(it).getString("name") })
        assertTrue("cec_tv_power = TV power" in on.messages(0).getJSONObject(0).getString("text"))

        val cancel = Model(calls("sleep_timer" to JSONObject().put("minutes", 0)))
        assertEquals(AskAnswer.Did("sleep off"), session(cancel, may = AskMay(tv = true), tv = tv).ask("no timer"))
        assertEquals(0, tv.slept)

        val power = Model(calls("tv" to JSONObject().put("id", "cec_tv_power")))
        assertEquals(AskAnswer.Did("ran TV power"), session(power, may = AskMay(tv = true), tv = tv).ask("tv off"))
        assertEquals(listOf("cec_tv_power"), tv.ran)

        // Allowed, but Power Setup is away: the model is told why, and offered nothing.
        val away = Model(says("Power Setup is not connected."))
        session(away, may = AskMay(tv = true), tv = null).ask("tv off")
        assertEquals(3, away.requests[0].getJSONArray("tools").length())
        assertTrue("need Power Setup" in away.messages(0).getJSONObject(0).getString("text"))
    }

    @Test
    fun aFailureLeavesNoTraceAndSaysWhy() = runBlocking {
        val model = Model()
        val ask = session(model)
        assertEquals(AskAnswer.Failed("The AI model's server didn't answer at nas:11434."), ask.ask("anything"))
        ask.ask("again")
        // The second try starts clean: the instructions and one question.
        assertEquals(2, model.messages().length())
        assertEquals("again", model.messages().getJSONObject(1).getString("text"))
    }

    @Test
    fun aConversationCarriesOnAndEveryCallIsAnswered() = runBlocking {
        val model = Model(
            calls("show" to JSONObject().put("ids", ids("t1")).put("say", "This one."), "open" to JSONObject().put("id", "t3")),
            says("It is from 2025."),
        )
        val ask = session(model)
        assertTrue(ask.ask("what was I watching") is AskAnswer.Here)
        assertEquals("small", run { ask.ask("when is it from"); ask.model })
        val sent = model.messages()
        assertEquals(listOf("system", "user", "assistant", "tool", "tool", "user"), (0 until sent.length()).map { sent.getJSONObject(it).getString("role") })
        assertEquals("Shown.", sent.getJSONObject(3).getString("text"))
        assertEquals("only the first ending counts", "Not run: the answer was already given.", sent.getJSONObject(4).getString("text"))
    }

    @Test
    fun aQuestionGivenUpLeavesTheNextOneAClearRun() = runBlocking {
        val sent = ArrayList<JSONObject>()
        var calls = 0
        val ask = AskSession(
            chat = { request ->
                sent += JSONObject(request)
                // The first question never gets its answer.
                if (calls++ == 0) awaitCancellation() else Result.success(says("Second.").toString())
            },
            snapshot = { home },
            searchPlugins = { emptyList() },
            titles = testSearchTitles,
            may = AskMay(),
            tv = null,
            words = words,
            language = "en",
        )
        val first = launch(start = CoroutineStart.UNDISPATCHED) { ask.ask("first") }
        first.cancelAndJoin()
        assertEquals(AskAnswer.Told("Second."), ask.ask("second"))
        val messages = sent.last().getJSONArray("messages")
        assertEquals(listOf("system", "user"), (0 until messages.length()).map { messages.getJSONObject(it).getString("role") })
        assertEquals("second", messages.getJSONObject(1).getString("text"))
    }

    @Test
    fun aModelThatNeverSettlesIsGivenUp() = runBlocking {
        val model = Model(*Array(8) { calls("find" to JSONObject().put("query", "saints")) })
        assertEquals(AskAnswer.Failed(null), session(model).ask("loop"))
        assertEquals(5, model.requests.size)
    }

    @Test
    fun anEmptyReplyIsAFailure() = runBlocking {
        assertEquals(AskAnswer.Failed(null), session(Model(says("  "))).ask("hm"))
    }

    @Test
    fun aRowOfTilesStepsDownASizeWhenItWouldNotFit() {
        val things = AskThings()
        val four = (1..4).map { things.named(testTile("l$it", kind = TileKind.LANDSCAPE), "Row") }
        assertEquals(320, answerSizes(four)[0].width.value.toInt())
        assertEquals(384, answerSizes(four.take(3))[0].width.value.toInt())
        assertNull(things["nope"])
    }

    @Test
    fun aLanguageLoungeIsNotWrittenInFollowsThePerson() {
        assertNull(languageName("sv"))
        assertEquals("Brazilian Portuguese", languageName("pt-BR"))
        val told = askInstructions(null, ZonedDateTime.now(), "Nothing yet.", AskMay(), hasTv = false, tvControls = emptyList())
        assertTrue("Answer in the language the person used." in told)
    }
}
