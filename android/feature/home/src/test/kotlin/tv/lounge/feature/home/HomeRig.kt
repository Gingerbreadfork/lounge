package tv.lounge.feature.home

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.ComposeContentTestRule
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import java.util.Collections
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import org.robolectric.RuntimeEnvironment
import tv.lounge.core.AskStatus
import tv.lounge.core.ChannelInfo
import tv.lounge.core.Core
import tv.lounge.core.CoreClient
import tv.lounge.core.GroupInfo
import tv.lounge.core.HomeSnapshot
import tv.lounge.core.ItemRef
import tv.lounge.core.KidsStatus
import tv.lounge.core.LayoutCommand
import tv.lounge.core.NoHandle
import tv.lounge.core.NowPlaying
import tv.lounge.core.Performed
import tv.lounge.core.PluginInfo
import tv.lounge.core.Row
import tv.lounge.core.RowInfo
import tv.lounge.core.ShaderScreensaver
import tv.lounge.core.SnapshotListener
import tv.lounge.core.SourceInfo
import tv.lounge.core.SpotlightKind
import tv.lounge.core.Stage
import tv.lounge.core.StageAction
import tv.lounge.core.StageSpotlight
import tv.lounge.core.Tile
import tv.lounge.core.UpdateNotice
import tv.lounge.design.LightState
import tv.lounge.design.LocalLightState
import tv.lounge.design.LoungeTheme
import tv.lounge.design.LoungeVisuals
import tv.lounge.platform.AndroidPlatform
import tv.lounge.platform.Prefs
import tv.lounge.power.PowerSetup
import tv.lounge.update.UpdateManager

/** A core that shows what it is given and notes what is pressed and asked of the layout. */
internal open class ShownCore(private val first: HomeSnapshot) : Core(NoHandle) {
    var listener: SnapshotListener? = null
    val performed: MutableList<String> = Collections.synchronizedList(ArrayList())
    val commands: MutableList<LayoutCommand> = Collections.synchronizedList(ArrayList())

    override fun snapshot() = first
    override fun addListener(listener: SnapshotListener) { this.listener = listener }
    override fun askStatus() = AskStatus(null, false, false)
    override fun kidsStatus() = KidsStatus(first.kids, true, emptyList(), null, null)
    override fun setClock24h(on: Boolean) = Unit
    override fun setLocale(tag: String) = tag
    /** What the home was last asked to say of a new version. */
    @Volatile var notice: UpdateNotice? = null
    override fun setUpdateNotice(notice: UpdateNotice?) { this.notice = notice }
    override fun perform(action: String): Performed {
        performed += action
        return Performed(null)
    }
    override fun command(command: LayoutCommand) { commands += command }
    override fun screensavers() = emptyList<ShaderScreensaver>()
    override fun plugins() = emptyList<PluginInfo>()
    override fun plugin(id: String) = plugins().firstOrNull { it.id == id }
    override fun someoneWatching() = Unit
    override fun availableChannels() = emptyList<ChannelInfo>()
    override fun recentApps() = 0u
    override fun appGroups() = emptyList<GroupInfo>()
    override fun appsOnly() = false
    override fun homeRows() = emptyList<RowInfo>()
    override fun hiddenItems() = emptyList<ItemRef>()
    override fun continueSources() = emptyList<SourceInfo>()
}

private fun spotlight(tile: Tile) = StageSpotlight(
    id = tile.id, kind = SpotlightKind.CONTENT, category = "Continue watching", title = tile.title, lines = emptyList(), progress = null,
    artworkPath = null, backdropPath = null, iconPath = null, lightArgb = 0xFFF2B263u, primary = StageAction("Continue", "open:" + tile.id), secondary = null,
    explanation = null, framed = false, artAspect = 0f, glowArgb = emptyList(), focalY = 0.5f, source = null, sourceIconPath = null,
)

internal fun homeOf(strip: List<Tile>, vararg rows: Row, kids: Boolean = false, nowPlaying: NowPlaying? = null): HomeSnapshot =
    testSnapshot(rows = rows.toList(), strip = strip).copy(stage = Stage(spotlights = strip.map(::spotlight), strip = strip), kids = kids, nowPlaying = nowPlaying)

/** How long the home's other threads are given to finish. */
private const val THREADS_WITHIN_NANOS = 2_000_000_000L

/** How long a test waits for what it expects. Long, since only a test that fails waits it out. */
internal const val WITHIN_MS = 30_000L

/** Waits for what the home gave to other threads, which on a TV is done long before the next key. */
internal fun letThreadsFinish() {
    val end = System.nanoTime() + THREADS_WITHIN_NANOS
    // Runs once all that was given to them before it has been taken up.
    runBlocking(Dispatchers.IO) { }
    while (threadsBusy() && System.nanoTime() < end) Thread.sleep(1)
}

/** Whether a thread behind [Dispatchers.IO] has work in hand, as its stack tells. */
private fun threadsBusy(): Boolean = Thread.getAllStackTraces().any { (thread, stack) ->
    thread.name.startsWith("DefaultDispatcher-worker") && stack.any { it.methodName == "executeTask" }
}

/** Lets other threads finish and the main thread take up what they bring, several times for work that leads to more. */
internal fun ComposeTestRule.settleThreads() = repeat(4) {
    letThreadsFinish()
    waitForIdle()
}

/** How far the clock goes at a time, and how often, for the home to settle after a key. */
private const val STEP_MS = 48L
private const val SETTLE_STEPS = 25

/** The whole home on a core of the test's own, driven by keys. */
@OptIn(ExperimentalTestApi::class)
internal class HomeRig(
    private val rule: ComposeContentTestRule,
    start: HomeSnapshot,
    prefs: Prefs.UiPrefs = Prefs.UiPrefs(onboardingDone = true, loaded = true),
    val shown: ShownCore = ShownCore(start),
    /** Run on the platform before the home is there to hear it. */
    beforeHome: (AndroidPlatform) -> Unit = {},
) {

    /** The settings the home is given. A test changes them as a sheet or the key service would. */
    var prefs by mutableStateOf(prefs)
    val platform = AndroidPlatform(RuntimeEnvironment.getApplication()).also {
        // As the home screen sets them once it is drawn and in front.
        it.inFront = { true }
        it.onScreen = { true }
    }

    init {
        val app = RuntimeEnvironment.getApplication()
        val power = PowerSetup(app)
        val core = CoreClient(shown)
        // On the test's clock, as frames are. On the real one the light would run the test's clock on to meet it.
        val light = LightState().apply { nanoTime = { rule.mainClock.currentTime * 1_000_000L } }
        beforeHome(platform)
        rule.setContent {
            LoungeTheme(visuals = LoungeVisuals.TierB.copy(shaderWallpaper = false)) {
                CompositionLocalProvider(LocalLightState provides light) {
                    HomeScreen(core, platform, Prefs(app), this@HomeRig.prefs, power, UpdateManager(app, power, "1.0.0"))
                }
            }
        }
        settle()
    }

    /**
     * Runs the test's clock on until the home is still. It goes a few frames at a time, with other
     * threads done before each step, since a sheet waits only so many frames for what they load.
     */
    fun settle() {
        val auto = rule.mainClock.autoAdvance
        rule.mainClock.autoAdvance = false
        repeat(SETTLE_STEPS) {
            rule.mainClock.advanceTimeBy(STEP_MS)
            rule.waitForIdle()
            letThreadsFinish()
        }
        rule.mainClock.autoAdvance = auto
        rule.waitForIdle()
    }

    fun press(key: Key) {
        rule.onRoot().performKeyInput { pressKey(key) }
        settle()
    }

    /** Holds [key] down for [ms]. */
    fun hold(key: Key, ms: Long) {
        rule.onRoot().performKeyInput { keyDown(key) }
        rule.mainClock.advanceTimeBy(ms)
        rule.onRoot().performKeyInput { keyUp(key) }
        settle()
    }

    fun show(snapshot: HomeSnapshot) {
        rule.runOnUiThread { shown.listener!!.onSnapshot(snapshot) }
        settle()
    }

    /** The words of what has focus, or null when nothing does. */
    fun focused(): String? = rule.onAllNodes(isFocused(), useUnmergedTree = true).fetchSemanticsNodes().firstOrNull()?.let { it.words().ifEmpty { "unnamed" } }
}

/** Everything a node says, its children's words included. */
internal fun SemanticsNode.words(): String =
    (config.getOrNull(SemanticsProperties.ContentDescription).orEmpty() + config.getOrNull(SemanticsProperties.Text)?.map { it.text }.orEmpty() + children.map { it.words() })
        .filter { it.isNotEmpty() }.joinToString(" | ")
