package tv.lounge.feature.home

import android.os.Bundle
import android.speech.SpeechRecognizer
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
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
import tv.lounge.core.TileKind
import tv.lounge.design.LoungeTheme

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

    private val words = object : AskWords {
        override fun sleepSet(minutes: Int) = "Ask AI set the sleep timer for $minutes minutes"
        override fun sleepOff() = "off"
        override fun ran(control: String) = control
    }

    @Before
    fun allowTheMicrophone() {
        shadowOf(RuntimeEnvironment.getApplication()).grantPermissions(MICROPHONE)
    }

    private fun says(text: String) = JSONObject().put("text", text).put("model", "small")

    private fun calls(name: String, args: JSONObject) = JSONObject().put("calls", JSONArray(listOf(JSONObject().put("id", "c0").put("name", name).put("arguments", args.toString()))))

    /** Shows the panel over a model that gives [replies] in turn, and fails once they run out. */
    private fun show(vararg replies: JSONObject, examples: List<String> = emptyList(), tv: AskTv? = null, heard: String? = null) {
        val left = ArrayDeque(replies.toList())
        val session = AskSession(
            chat = { request ->
                asked += JSONObject(request).getJSONArray("messages").let { it.getJSONObject(it.length() - 1).getString("text") }
                left.removeFirstOrNull()?.let { Result.success(it.toString()) } ?: Result.failure(IllegalStateException("The AI model's server didn't answer at nas:11434."))
            },
            snapshot = { home },
            searchPlugins = { emptyList() },
            titles = testSearchTitles,
            may = AskMay(tv = tv != null),
            tv = tv,
            words = words,
            language = "en",
        )
        rule.setContent {
            LoungeTheme {
                AskPanel(
                    language = null,
                    visibleState = MutableTransitionState(true),
                    session = session,
                    heard = heard,
                    listensHere = true,
                    examples = examples,
                    aloud = false,
                    quiet = { true },
                    onTvScreen = null,
                    onAsked = {},
                    onOpen = { things -> opened += things.map { it.tile.id } },
                    onPressed = { thing -> opened += "pressed " + thing.tile.id },
                    onDid = { did = it },
                    onSearch = { searched = it },
                    onDismiss = { closed++ },
                )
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
    fun somethingDoneEndsThePanelWithItsWords() {
        val tv = object : AskTv {
            override suspend fun controls() = emptyList<AskTvControl>()
            override suspend fun run(id: String) = Unit
            override fun sleep(minutes: Int) = Unit
        }
        show(calls("sleep_timer", JSONObject().put("minutes", 30)), tv = tv)
        hear("turn off in half an hour")
        assertEquals("Ask AI set the sleep timer for 30 minutes", did)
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

    @Test
    fun backClosesThePanelFromAnAnswer() {
        show(says("Yes."))
        hear("is it on")
        press(Key.Back)
        assertEquals(1, closed)
    }
}
