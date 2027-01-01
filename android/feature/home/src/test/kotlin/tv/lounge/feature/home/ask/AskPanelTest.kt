package tv.lounge.feature.home.ask

import android.os.Bundle
import android.speech.SpeechRecognizer
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.pressKey
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.CompletableDeferred
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowSpeechRecognizer
import tv.lounge.core.HomeSnapshot
import tv.lounge.core.Row
import tv.lounge.core.TileKind
import tv.lounge.design.LoungeTheme
import tv.lounge.feature.home.screensaver.words
import tv.lounge.feature.home.search.MICROPHONE
import tv.lounge.feature.home.search.SearchScreen
import tv.lounge.feature.home.search.heard
import tv.lounge.feature.home.testRow
import tv.lounge.feature.home.testSearchTitles
import tv.lounge.feature.home.testSnapshot
import tv.lounge.feature.home.testTile

/** Ask AI's panel: from what was heard to the answer, and what each answer leaves the remote to do. */
@OptIn(ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
class AskPanelTest {
    @get:Rule val rule = createComposeRule()

    private val film = testTile("jf:1", title = "Neon Vigil", subtitle = "2025", kind = TileKind.LANDSCAPE, provider = "jellyfin")
    private val home = testSnapshot(rows = listOf(testRow("continue", film, title = "Continue watching")), allApps = listOf(testTile("app:youtube", title = "YouTube")))
    private val asked = ArrayList<String>()
    private val opened = ArrayList<String>()
    private var did: String? = null
    private var searched: String? = null
    private var closed = 0
    private var written by mutableStateOf("")
    private val answered = ArrayList<Pair<String, AskAnswer>>()

    private val owner = object : LifecycleOwner {
        val registry = LifecycleRegistry(this)
        override val lifecycle: Lifecycle get() = registry
    }

    private val words = object : AskWords {
        override fun sleepSet(minutes: Int) = "Ask AI set the sleep timer for $minutes minutes"
        override fun sleepOff() = "off"
        override fun ran(control: String) = control
        override fun alreadySo() = "Already as you asked"
        override fun oneAtATime() = "One thing at a time. Ask again for the rest."
        override fun pressed(key: String) = "pressed $key"
        override val guide = "TV guide"
        override fun tidied(what: Tidy) = "did ${what.word}"
        override fun themeSet(name: String) = "theme $name"
        override fun kidsStarted() = "kids mode started"
    }

    @Before
    fun allowTheMicrophone() {
        owner.registry.currentState = Lifecycle.State.RESUMED
        shadowOf(RuntimeEnvironment.getApplication()).grantPermissions(MICROPHONE)
    }

    private fun says(text: String) = JSONObject().put("text", text).put("model", "small")

    private fun calls(name: String, args: JSONObject) = JSONObject().put("calls", JSONArray(listOf(JSONObject().put("id", "c0").put("name", name).put("arguments", args.toString()))))

    /** Shows the panel over a model that gives [replies] in turn, and fails once they run out. */
    private fun show(
        vararg replies: JSONObject,
        examples: List<String> = emptyList(),
        tv: AskTv? = null,
        heard: String? = null,
        over: HomeSnapshot = home,
        may: AskMay = AskMay(tv = tv != null),
        wait: CompletableDeferred<Unit>? = null,
        listens: Boolean = true,
        found: List<Row> = emptyList(),
        searching: CompletableDeferred<Unit>? = null,
    ) {
        val left = ArrayDeque(replies.toList())
        val session = AskSession(
            chat = { request ->
                asked += JSONObject(request).getJSONArray("messages").let { it.getJSONObject(it.length() - 1).getString("text") }
                wait?.await()
                left.removeFirstOrNull()?.let { Result.success(it.toString()) } ?: Result.failure(IllegalStateException("The AI model's server didn't answer at nas:11434."))
            },
            snapshot = { over },
            searchPlugins = {
                searching?.await()
                found
            },
            titles = testSearchTitles,
            may = may,
            tv = tv,
            words = words,
            language = "en",
        )
        rule.setContent {
            LoungeTheme {
                CompositionLocalProvider(LocalLifecycleOwner provides owner) {
                    AskPanel(
                        language = null,
                        visibleState = MutableTransitionState(true),
                        session = session,
                        heard = heard,
                        heardSpoken = listens,
                        listensHere = listens,
                        examples = examples,
                        aloud = false,
                        quiet = { true },
                        onTvScreen = null,
                        onAsked = {},
                        onOpen = { things -> opened += things.map { it.tile.id } },
                        onPressed = { thing -> opened += "pressed " + thing.tile.id },
                        onDid = { words, _ -> did = words },
                        saying = { written },
                        onAnswered = { said, answer -> answered += said to answer },
                        onSearch = { searched = it },
                        onDismiss = { closed++ },
                    )
                }
            }
        }
        rule.waitForIdle()
    }

    private fun hear(said: String) {
        val speech = shadowOf(ShadowSpeechRecognizer.getLatestSpeechRecognizer())
        rule.runOnIdle { speech.triggerOnResults(Bundle().apply { putStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION, arrayListOf(said)) }) }
        rule.waitForIdle()
    }

    private fun press(key: Key) {
        rule.onNode(isFocused()).performKeyInput { pressKey(key) }
        rule.waitForIdle()
    }

    @Test
    fun askAgainOnATvThatHearsNothingGoesToSearchForTheNextQuestion() {
        show(says("It is a film about moths."), heard = "what is neon vigil", listens = false)
        rule.onNode(isFocused()).assert(hasText("Ask again"))
        press(Key.DirectionCenter)
        assertEquals("" to 0, searched to closed)
    }

    @Test
    fun whatIsHeardIsAnsweredUnderTheMarkOfAnAi() {
        show(says("It is from 2025."))
        rule.onNode(hasText("Say a title, or ask in your own words")).assertExists()
        hear("when is neon vigil from")
        assertEquals(listOf("when is neon vigil from"), asked)
        rule.onNode(hasText("It is from 2025.")).assertExists()
        rule.onNode(hasText("when is neon vigil from")).assertExists()
        rule.onNode(hasText("AI answer")).assertExists()
        rule.onNode(hasText("Written by AI (small). It can get things wrong.")).assertExists()
        rule.onNode(isFocused()).assert(hasText("Ask again"))
        // Asking again listens anew, in the same conversation.
        press(Key.DirectionCenter)
        rule.onNode(hasText("Say a title, or ask in your own words")).assertExists()
        press(Key.DirectionRight)
    }

    @Test
    fun aQuestionToTryIsAskedWhenPressed() {
        show(says("Neon Vigil."), examples = listOf("What was I watching?", "Open YouTube"))
        rule.onNode(hasText("Things you can ask")).assertExists()
        rule.onNode(isFocused()).assert(hasText("Cancel"))
        press(Key.DirectionUp)
        rule.onNode(isFocused()).assert(hasText("Open YouTube"))
        press(Key.DirectionUp)
        press(Key.DirectionCenter)
        assertEquals(listOf("What was I watching?"), asked)
        rule.onNode(hasText("Neon Vigil.")).assertExists()
    }

    @Test
    fun thingsShownAreTilesToOpenWithWhatToAskNextBesideThem() {
        show(
            calls("show", JSONObject().put("ids", JSONArray(listOf("t1", "t2"))).put("say", "Two to pick from.").put("more", JSONArray(listOf("Only films")))),
            says("Only this one."),
        )
        hear("what is there")
        rule.onNode(hasText("Two to pick from.")).assertExists()
        rule.onNode(isFocused()).assert(hasContentDescription("Neon Vigil", substring = true))
        press(Key.DirectionRight)
        rule.onNode(isFocused()).assert(hasContentDescription("YouTube", substring = true))
        press(Key.DirectionCenter)
        assertEquals(listOf("pressed app:youtube"), opened)
        // Down lands on Ask again from any tile, and a follow-up is a button beside it.
        press(Key.DirectionDown)
        rule.onNode(isFocused()).assert(hasText("Ask again"))
        press(Key.DirectionRight)
        rule.onNode(isFocused()).assert(hasText("Only films"))
        press(Key.DirectionCenter)
        assertEquals(listOf("what is there", "Only films"), asked)
        rule.onNode(hasText("Only this one.")).assertExists()
    }

    @Test
    fun aQuestionTheTvsOwnScreenTookIsAskedAtOnceAndAskingAgainListensHere() {
        show(says("Paris."), says("Lyon."), heard = "capital of France")
        assertEquals(listOf("capital of France"), asked)
        rule.onNode(hasText("Paris.")).assertExists()
        rule.onNode(isFocused()).assert(hasText("Ask again"))
        press(Key.DirectionCenter)
        rule.onNode(hasText("Say a title, or ask in your own words")).assertExists()
        hear("and the third largest city")
        assertEquals(listOf("capital of France", "and the third largest city"), asked)
        rule.onNode(hasText("Lyon.")).assertExists()
    }

    @Test
    fun oneThingAskedForOpensWithoutAnotherPress() {
        show(calls("open", JSONObject().put("id", "t2")))
        hear("open youtube")
        assertEquals(listOf("app:youtube"), opened)
    }

    @Test
    fun theAnswerShowsAsItIsWrittenAndWhatIsLookedForIsNamed() {
        val wait = CompletableDeferred<Unit>()
        val searching = CompletableDeferred<Unit>()
        show(calls("find", JSONObject().put("query", "horror")), says("Nothing scary is on this TV."), heard = "any horror films", wait = wait, searching = searching)
        rule.onNode(hasText("Thinking…")).assertExists()
        // The model's words so far take the place of the waiting line.
        rule.runOnIdle { written = "Nothing scary" }
        rule.waitForIdle()
        rule.onNode(hasText("Nothing scary")).assertExists()
        rule.onNode(hasText("Thinking…")).assertDoesNotExist()
        rule.runOnIdle { written = "" }
        wait.complete(Unit)
        rule.waitForIdle()
        rule.onNode(hasText("Looking for “horror”…")).assertExists()
        searching.complete(Unit)
        rule.waitForIdle()
        rule.onNode(hasText("Nothing scary is on this TV.")).assertExists()
        // Each answer is passed on with its question, for a phone that asked it.
        assertEquals(listOf("any horror films" to AskAnswer.Told("Nothing scary is on this TV.")), answered)
    }

    @Test
    fun somethingDoneEndsThePanelWithItsWords() {
        val tv = object : AskTv {
            override suspend fun controls() = emptyList<AskTvControl>()
            override suspend fun run(id: String) = Unit
            override fun sleep(minutes: Int) = Unit
        }
        show(calls("sleep_timer", JSONObject().put("minutes", 30)), tv = tv)
        hear("turn off in half an hour")
        // Nothing is done until the person says yes, which has focus.
        rule.onNode(hasText("Set the sleep timer for 30 minutes?")).assertExists()
        rule.onNode(hasText("AI answer")).assertExists()
        assertEquals(null, did)
        rule.onNode(isFocused()).assert(hasText("Yes, go ahead"))
        press(Key.DirectionCenter)
        assertEquals("Ask AI set the sleep timer for 30 minutes", did)
    }

    @Test
    fun yesCountsOnceHoweverOftenItIsPressed() {
        var ran = 0
        val finish = CompletableDeferred<Unit>()
        val tv = object : AskTv {
            override suspend fun controls() = listOf(AskTvControl("sleep", "Everything off"))
            override suspend fun run(id: String) {
                ran++
                finish.await()
            }
            override fun sleep(minutes: Int) = Unit
        }
        show(calls("tv", JSONObject().put("id", "sleep")), tv = tv)
        hear("turn it all off")
        // Two presses before the panel is drawn again are one yes.
        val yes = rule.onNode(isFocused()).fetchSemanticsNode().config[SemanticsActions.OnClick].action!!
        rule.runOnUiThread { repeat(2) { yes() } }
        rule.waitForIdle()
        // While it is being done, neither another yes nor Back counts.
        rule.onNode(hasText("One moment…")).assertExists()
        press(Key.DirectionCenter)
        press(Key.Back)
        assertEquals(0, closed)
        rule.runOnIdle { finish.complete(Unit) }
        rule.waitForIdle()
        assertEquals(1, ran)
        assertEquals("Everything off", did)
    }

    @Test
    fun whatCouldNotBeDoneSaysSoAndOffersNoSearch() {
        val tv = object : AskTv {
            override suspend fun controls() = listOf(AskTvControl("sleep", "Everything off"))
            override suspend fun run(id: String) = error("The TV didn't answer.")
            override fun sleep(minutes: Int) = Unit
        }
        show(calls("tv", JSONObject().put("id", "sleep")), tv = tv)
        hear("turn it all off")
        press(Key.DirectionCenter)
        rule.onNode(hasText("That didn't work")).assertExists()
        rule.onNode(hasText("The TV didn't answer.")).assertExists()
        rule.onNode(hasText("Search for it instead")).assertDoesNotExist()
        assertEquals(null, did)
    }

    @Test
    fun aSceneIsAskedAboutAsSomethingToRun() {
        val scene = testTile("plugin:ha:movie", title = "Movie time", kind = TileKind.COMPACT, glyph = "scene")
        val room = testSnapshot(rows = listOf(testRow("plugin:ha:room", scene, title = "Living room", kind = TileKind.COMPACT)))
        show(calls("open", JSONObject().put("id", "t1")), over = room, may = AskMay(switches = true))
        hear("movie time")
        rule.onNode(hasText("Run Movie time?")).assertExists()
        press(Key.DirectionCenter)
        assertEquals(listOf("plugin:ha:movie"), opened)
    }

    @Test
    fun theCardAsksWhatWasAskedForWithALineForEachWay() {
        val lamp = testTile("plugin:ha:lamp", title = "Sofa lamp", kind = TileKind.COMPACT, glyph = "light", on = true)
        val fan = testTile("plugin:ha:fan", title = "Fan", kind = TileKind.COMPACT, glyph = "fan", on = false)
        val room = testSnapshot(rows = listOf(testRow("plugin:ha:room", lamp, fan, title = "Living room", kind = TileKind.COMPACT)))
        fun call(id: String, on: Boolean) = JSONObject().put("id", id).put("name", "open").put("arguments", JSONObject().put("id", id).put("on", on).toString())
        show(
            JSONObject().put("calls", JSONArray(listOf(call("t1", false), call("t2", true)))),
            over = room,
            may = AskMay(switches = true),
        )
        hear("sofa lamp off and the fan on")
        rule.onNode(hasText("Turn off Sofa lamp?\nTurn on Fan?")).assertExists()
        press(Key.DirectionCenter)
        assertEquals(listOf("plugin:ha:lamp", "plugin:ha:fan"), opened)
    }

    @Test
    fun aLampThatIsOnAlreadyIsNotAskedAboutAsTurnedOff() {
        val lamp = testTile("plugin:ha:lamp", title = "Sofa lamp", kind = TileKind.COMPACT, glyph = "light", on = true)
        val room = testSnapshot(rows = listOf(testRow("plugin:ha:room", lamp, title = "Living room", kind = TileKind.COMPACT)))
        show(calls("open", JSONObject().put("id", "t1").put("on", true)), over = room, may = AskMay(switches = true))
        hear("sofa lamp on")
        rule.onNode(hasText("Turn on Sofa lamp?")).assertExists()
        press(Key.DirectionCenter)
        assertEquals("Already as you asked", did)
        assertEquals(emptyList<String>(), opened)
    }

    /** Has the home paused, as when another app comes to the front. */
    private fun leave() {
        rule.runOnUiThread { owner.registry.currentState = Lifecycle.State.STARTED }
        rule.waitForIdle()
    }

    @Test
    fun leavingLoungeClosesThePanelAndDropsAnAnswerStillToCome() {
        // Without the microphone, a typed question or one the TV's own screen took is still asked.
        shadowOf(RuntimeEnvironment.getApplication()).denyPermissions(MICROPHONE)
        val answer = CompletableDeferred<Unit>()
        show(calls("open", JSONObject().put("id", "t2")), heard = "open youtube", wait = answer)
        assertEquals(listOf("open youtube"), asked)
        leave()
        assertEquals(1, closed)
        rule.runOnIdle { answer.complete(Unit) }
        rule.waitForIdle()
        assertEquals(emptyList<String>(), opened)
    }

    @Test
    fun whatThePersonSaidYesToIsSeenThroughWhenTheyLeave() {
        val finish = CompletableDeferred<Unit>()
        val tv = object : AskTv {
            override suspend fun controls() = listOf(AskTvControl("sleep", "Everything off"))
            override suspend fun run(id: String) = finish.await()
            override fun sleep(minutes: Int) = Unit
        }
        show(calls("tv", JSONObject().put("id", "sleep")), tv = tv)
        hear("turn it all off")
        press(Key.DirectionCenter)
        leave()
        assertEquals(0, closed)
        rule.runOnIdle { finish.complete(Unit) }
        rule.waitForIdle()
        assertEquals("Everything off", did)
    }

    @Test
    fun sayingNoToWhatAskAiWouldDoClosesThePanelWithNothingDone() {
        val tv = object : AskTv {
            override suspend fun controls() = listOf(AskTvControl("sleep", "Everything off"))
            override suspend fun run(id: String) = error("not to be run")
            override fun sleep(minutes: Int) = Unit
        }
        show(calls("tv", JSONObject().put("id", "sleep")), tv = tv)
        hear("turn it all off")
        rule.onNode(hasText("TV controls: Everything off?")).assertExists()
        press(Key.DirectionRight)
        rule.onNode(isFocused()).assert(hasText("Cancel"))
        press(Key.DirectionCenter)
        assertEquals(1, closed)
        assertEquals(null, did)
    }

    @Test
    fun okLetGoAsTheQuestionArrivesIsNotAYes() {
        var ran = false
        val tv = object : AskTv {
            override suspend fun controls() = listOf(AskTvControl("sleep", "Everything off"))
            override suspend fun run(id: String) { ran = true }
            override fun sleep(minutes: Int) = Unit
        }
        val answer = CompletableDeferred<Unit>()
        show(calls("tv", JSONObject().put("id", "sleep")), tv = tv, heard = "turn it all off", wait = answer)
        // OK goes down on Cancel, and the question is on screen before it comes up.
        rule.onNode(isFocused()).assert(hasText("Cancel"))
        rule.onNode(isFocused()).performKeyInput { keyDown(Key.DirectionCenter) }
        rule.runOnIdle { answer.complete(Unit) }
        rule.waitForIdle()
        rule.onNode(isFocused()).assert(hasText("Yes, go ahead"))
        rule.onNode(isFocused()).performKeyInput { keyUp(Key.DirectionCenter) }
        rule.waitForIdle()
        assertEquals(false to null, ran to did)
        rule.onNode(hasText("TV controls: Everything off?")).assertExists()
        // A press of its own is a yes.
        press(Key.DirectionCenter)
        assertEquals(true, ran)
    }

    @Test
    fun noAnswerSaysWhyAndLeavesSearchAPressAway() {
        show()
        hear("neon vigil")
        rule.onNode(hasText("No answer from the AI")).assertExists()
        rule.onNode(hasText("The AI model's server didn't answer at nas:11434.")).assertExists()
        rule.onNode(hasText("AI answer")).assertDoesNotExist()
        rule.onNode(isFocused()).assert(hasText("Try again"))
        press(Key.DirectionRight)
        rule.onNode(isFocused()).assert(hasText("Search for it instead"))
        press(Key.DirectionCenter)
        assertEquals("neon vigil", searched)
    }

    private fun showSearch(typed: String, askAi: Boolean, asked: (String) -> Unit = {}) {
        rule.setContent {
            LoungeTheme {
                SearchScreen(
                    snapshot = home,
                    visibleState = MutableTransitionState(true),
                    onTileFocused = { _, _ -> },
                    onTileClick = {},
                    onTileLongPress = { _, _, _, _ -> },
                    onClose = {},
                    pendingQuery = typed,
                    onAsk = if (askAi) { words, _ -> asked(words) } else null,
                )
            }
        }
        rule.waitForIdle()
    }

    @Test
    fun whatIsTypedInSearchCanBeAskedOfTheAiOnceItIsOn() {
        var words: String? = null
        showSearch(" something with moths ", askAi = true) { words = it }
        rule.onNode(hasText("Ask AI about “something with moths”")).performSemanticsAction(SemanticsActions.OnClick)
        rule.waitForIdle()
        assertEquals("something with moths", words)
    }

    @Test
    fun searchOffersNoAskingWhileAskAiIsOff() {
        showSearch("something with moths", askAi = false)
        rule.onNode(hasText("Ask AI about", substring = true)).assertDoesNotExist()
    }

    @Test
    fun oneLetterIsNotAQuestion() {
        showSearch("y", askAi = true)
        rule.onNode(hasText("Ask AI about", substring = true)).assertDoesNotExist()
    }

    @Test
    fun backClosesThePanelFromAnAnswer() {
        show(says("Yes."))
        hear("is it on")
        press(Key.Back)
        assertEquals(1, closed)
    }
}
