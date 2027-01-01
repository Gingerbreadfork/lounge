package tv.lounge.feature.home.ask

import android.os.Looper
import android.speech.tts.TextToSpeech
import androidx.compose.foundation.layout.Column
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import java.util.Locale
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowTextToSpeech
import tv.lounge.core.AskStatus
import tv.lounge.core.CoreClient
import tv.lounge.core.PluginInfo
import tv.lounge.design.LoungeTheme
import tv.lounge.feature.home.ShownCore
import tv.lounge.feature.home.WITHIN_MS
import tv.lounge.feature.home.homeOf
import tv.lounge.platform.Prefs

/** Ask AI in Settings says when the TV cannot read answers aloud. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
class AskSheetTest {
    @get:Rule val rule = createComposeRule()

    private val noVoice = "This TV has no voice for Lounge's language, so answers are not read aloud."
    private val usual = "Only when you asked by voice and nothing is playing"

    private val answers = PluginInfo(
        id = "tv.example.model", name = "Model", version = "1", description = "", publisher = "", publisherName = "", kinds = listOf(ASSISTANT_KIND),
        fetchHosts = emptyList(), selfSignedServers = false, enabled = true, builtIn = true, configured = true, refreshMinutes = 60u, lastRefreshMs = null,
        lastError = null, ask = null, note = null, items = 0u, settings = emptyList(), forApps = emptyList(), updateAsksToReach = emptyList(),
    )

    private val core = CoreClient(object : ShownCore(homeOf(emptyList())) {
        override fun plugins() = listOf(answers)
        override fun askStatus() = AskStatus(answers.id, false, false)
    })

    private fun show(aloud: Boolean, voice: Boolean?) {
        val prefs = Prefs(RuntimeEnvironment.getApplication())
        val ui = Prefs.UiPrefs(onboardingDone = true, loaded = true, askAloud = aloud)
        rule.setContent {
            LoungeTheme { Column { AskSheet(core, prefs, ui, onModel = {}, onChoose = {}, firstFocus = FocusRequester(), cameFrom = null, voiceFor = { _, _ -> voice }) } }
        }
        rule.waitUntil(WITHIN_MS) { said("Read answers aloud") == 1 }
        rule.waitForIdle()
    }

    private fun said(text: String) = rule.onAllNodesWithText(text, useUnmergedTree = true).fetchSemanticsNodes().size

    @Test
    fun aTvWithNoVoiceSaysSoUnderTheSwitch() {
        show(aloud = true, voice = false)
        assertEquals(1 to 0, said(noVoice) to said(usual))
    }

    @Test
    fun aTvWithAVoiceSaysWhenAnswersAreRead() {
        show(aloud = true, voice = true)
        assertEquals(0 to 1, said(noVoice) to said(usual))
    }

    @Test
    fun nothingIsSaidOfTheVoiceWhileTheSwitchIsOff() {
        show(aloud = false, voice = false)
        assertEquals(0 to 1, said(noVoice) to said(usual))
    }

    @Test
    fun aTvThatDoesNotAnswerIsNotCalledSilent() {
        show(aloud = true, voice = null)
        assertEquals(0 to 1, said(noVoice) to said(usual))
    }

    /** Asks for a voice in [locale] of an engine that starts with [status] and speaks English. */
    private fun asked(locale: Locale, status: Int): Boolean? {
        val answer = CompletableDeferred<Boolean?>()
        CoroutineScope(Dispatchers.Main).launch { answer.complete(hasVoice(RuntimeEnvironment.getApplication(), locale)) }
        shadowOf(Looper.getMainLooper()).idle()
        val engine = shadowOf(ShadowTextToSpeech.getLastTextToSpeechInstance())
        ShadowTextToSpeech.addLanguageAvailability(Locale.ENGLISH)
        engine.onInitListener.onInit(status)
        shadowOf(Looper.getMainLooper()).idle()
        assertTrue("the engine is let go once it has answered", engine.isShutdown)
        return answer.getCompleted()
    }

    @Test
    fun theTvsSpeechEngineSaysWhetherItHasAVoice() {
        assertEquals(true, asked(Locale.ENGLISH, TextToSpeech.SUCCESS))
        assertEquals(false, asked(Locale.forLanguageTag("hu"), TextToSpeech.SUCCESS))
        // An engine that does not start has no voice at all.
        assertEquals(false, asked(Locale.ENGLISH, TextToSpeech.ERROR))
    }
}
