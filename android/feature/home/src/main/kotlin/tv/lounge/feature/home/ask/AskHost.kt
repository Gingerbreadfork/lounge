package tv.lounge.feature.home.ask

import android.content.Context
import android.content.res.Resources
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import tv.lounge.core.CoreClient
import tv.lounge.core.PlaybackStatus
import tv.lounge.core.Tile
import tv.lounge.core.reason
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.R as DesignR
import tv.lounge.platform.Prefs
import tv.lounge.power.PowerSetup
import tv.lounge.power.PowerStatus
import tv.lounge.feature.home.HomeState
import tv.lounge.feature.home.Overlay
import tv.lounge.feature.home.R
import tv.lounge.feature.home.screensaver.words
import tv.lounge.feature.home.search.SearchTitles
import tv.lounge.feature.home.search.heard
import tv.lounge.feature.home.search.listensHere
import tv.lounge.feature.home.sheets.SheetRow
import tv.lounge.feature.home.sheets.WHOLE
import tv.lounge.feature.home.spokenList
import tv.lounge.feature.home.title
import tv.lounge.feature.home.tv.PhoneTvControls
import tv.lounge.feature.home.tv.SLEEP_TIMER

/**
 * Keeps the home told whether Ask AI can answer. It reads again whenever what is open changes, and
 * every couple of seconds while a sheet where Ask AI is set up is open, so the top bar follows.
 */
@Composable
internal fun AskWatch(core: CoreClient, state: HomeState) {
    val scope = rememberCoroutineScope()
    val open = state.overlay
    LaunchedEffect(open) {
        do {
            state.readAsk(core)
            delay(2_000)
        } while (open == Overlay.AskAi || open is Overlay.PluginDetail || open is Overlay.PluginSheet)
    }
    // A phone may have set it up while another app was in front.
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { scope.launch { state.readAsk(core) } }
}

/** Reads afresh whether Ask AI can answer, and whether what answers does so alone. */
internal suspend fun HomeState.readAsk(core: CoreClient) {
    val status = withContext(Dispatchers.IO) { core.askStatus() }
    // Ask AI is no part of Kids mode.
    askReady = status.ready && !kids
    askAlone = status.alone
}

/** How far ahead Ask AI is told of what is on TV. */
private const val GUIDE_HOURS = 6u

/** The TV's own controls through Power Setup, as Ask AI uses them. */
private class PowerAskTv(private val power: PowerSetup, context: Context) : AskTv {
    private val controls = PhoneTvControls(power, context)

    override suspend fun controls(): List<AskTvControl> =
        controls.list().controls.filter { it.id != SLEEP_TIMER }.map { AskTvControl(it.id, listOfNotNull(it.group, it.title).joinToString(" ")) }

    // Seen through even when the panel closes first, as a press of Home has it do.
    override suspend fun run(id: String) = power.finish { controls.run(id) }

    override fun sleep(minutes: Int) = if (minutes == 0) power.sleepTimer.cancel() else power.sleepTimer.set(minutes)
}

private class ResourceAskWords(private val resources: Resources) : AskWords {
    override fun sleepSet(minutes: Int): String = resources.getQuantityString(R.plurals.ask_did_sleep, minutes, minutes)
    override fun sleepOff(): String = resources.getString(R.string.ask_did_sleep_off)
    override fun ran(control: String): String = resources.getString(R.string.ask_did_tv, control)

    override fun alreadySo(): String = resources.getString(R.string.ask_did_already)
    override fun oneAtATime(): String = resources.getString(R.string.ask_confirm_one_at_a_time)

    override fun pressed(key: String): String = resources.getString(
        when (key) {
            "pause" -> R.string.ask_did_paused
            "play" -> R.string.ask_did_playing
            "next" -> R.string.ask_did_next
            "previous" -> R.string.ask_did_previous
            "stop" -> R.string.ask_did_stopped
            "volume_up" -> R.string.ask_did_volume_up
            "volume_down" -> R.string.ask_did_volume_down
            else -> R.string.ask_did_mute
        },
    )

    override val guide: String get() = resources.getString(DesignR.string.common_tv_guide)
}

/**
 * Ask AI's panel with what it needs from the home: one conversation with the model for as long as
 * the panel is up, what Ask AI has been allowed, and where its answers lead. [onDone] closes the
 * panel, opens each tile it is given as a press would, and puts its words in the corner.
 */
@Composable
internal fun AskHost(
    ask: Overlay.Voice,
    visibleState: MutableTransitionState<Boolean>,
    core: CoreClient,
    uiPrefs: Prefs.UiPrefs,
    prefs: Prefs,
    power: PowerSetup,
    listensHere: Boolean,
    alone: Boolean,
    onKey: (String) -> Unit,
    onTvScreen: (() -> Unit)?,
    onDone: (open: List<Tile>, say: String?) -> Unit,
    onSearch: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    val resources = LocalResources.current
    val scope = rememberCoroutineScope()
    val titles = SearchTitles(
        apps = stringResource(R.string.search_screen_row_apps),
        continueWatching = stringResource(R.string.search_screen_row_continue),
        yourApps = stringResource(R.string.search_screen_row_your_apps),
    )
    val language = stringResource(DesignR.string.language_tag)
    // The core's calls block and cannot be stopped, so they run apart from the panel: a question
    // given up is let go of at once, and its answer is dropped when it comes.
    val apart = remember { CoroutineScope(SupervisorJob() + Dispatchers.IO) }
    val session = remember(ask) {
        AskSession(
            chat = { request -> apart.async { core.chat(request).fold({ Result.success(it) }, { Result.failure(IllegalStateException(it.reason)) }) }.await() },
            snapshot = { core.snapshots.value },
            searchPlugins = { query -> apart.async { core.searchPlugins(query) }.await() },
            titles = titles,
            may = AskMay(switches = uiPrefs.askSwitches, tv = uiPrefs.askTv),
            // The TV's controls answer only while Power Setup is connected.
            tv = if (power.status.value is PowerStatus.Ready) PowerAskTv(power, context) else null,
            words = ResourceAskWords(resources),
            language = language,
            facts = { ids -> apart.async { core.facts(ids) }.await() },
            guide = if ((core.snapshots.value.rows + core.snapshots.value.hiddenRows).any { it.id == "live" }) {
                { apart.async { core.guide(System.currentTimeMillis(), GUIDE_HOURS) }.await() }
            } else {
                null
            },
            remote = AskRemote(onKey),
            alone = alone,
        )
    }
    val continueExample = stringResource(R.string.ask_example_continue)
    val newExample = stringResource(R.string.ask_example_new)
    val openExample = core.snapshots.value.rows.firstOrNull { it.id == "apps" }?.tiles?.firstOrNull { it.id.startsWith("app:") }?.let { stringResource(R.string.ask_example_open, it.title) }
    // Settled as the panel opens, so the last showing does not vanish while it is being read.
    // They are questions about this TV, which an assistant that answers alone knows nothing of.
    val examples = remember(ask) { if (uiPrefs.askExamplesLeft > 0 && !alone) listOfNotNull(continueExample, newExample, openExample) else emptyList() }
    // A panel still leaving when the next opens keeps nothing of the last question.
    key(ask) {
        AskPanel(
            language = uiPrefs.language,
            visibleState = visibleState,
            session = session,
            heard = ask.heard,
            heardSpoken = !ask.typed,
            listensHere = listensHere,
            examples = examples,
            aloud = uiPrefs.askAloud,
            quiet = { core.snapshots.value.nowPlaying?.status != PlaybackStatus.PLAYING },
            onTvScreen = onTvScreen,
            onAsked = { scope.launch { prefs.useAskExample() } },
            onOpen = { things ->
                val switched = things.filter { it.switches }.map { it.tile.title }
                onDone(things.map { it.tile }, if (switched.isEmpty()) null else resources.getString(R.string.ask_switched, spokenList(resources, switched)))
            },
            // A tile the person pressed themselves needs no word about who pressed it.
            onPressed = { thing -> onDone(listOf(thing.tile), null) },
            onDid = { words -> onDone(emptyList(), words) },
            onSearch = onSearch,
            onDismiss = onDismiss,
        )
    }
}

/** What the Settings list shows of Ask AI: whether it is on, once that is known, and the way to its sheet. */
internal class AskRow(val on: Boolean?, val open: () -> Unit)

internal val LocalAskRow = compositionLocalOf { AskRow(null) {} }

/** Ask AI's row in the list Settings opens on. */
@Composable
internal fun AskSettingsRow(focusRequester: FocusRequester?) {
    val colors = LoungeTheme.colors
    val row = LocalAskRow.current
    SheetRow(
        icon = LoungeIcons.Mic,
        title = stringResource(R.string.ask_title),
        subtitle = stringResource(R.string.ask_settings_subtitle),
        subtitleLines = WHOLE,
        value = row.on?.let { stringResource(if (it) DesignR.string.common_on else DesignR.string.common_off) },
        accent = if (row.on == true) colors.signal else colors.dust,
        onClick = row.open,
        focusRequester = focusRequester,
    )
}
