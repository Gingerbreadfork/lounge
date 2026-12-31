package tv.lounge.feature.home.ask

import android.content.Context
import android.content.res.Resources
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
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
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import tv.lounge.core.CoreClient
import tv.lounge.core.LayoutCommand
import tv.lounge.core.PlaybackStatus
import tv.lounge.core.Tile
import tv.lounge.core.reason
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.OwnRoom
import tv.lounge.design.R as DesignR
import tv.lounge.platform.Prefs
import tv.lounge.power.PowerSetup
import tv.lounge.power.PowerStatus
import tv.lounge.feature.home.HomeState
import tv.lounge.feature.home.Overlay
import tv.lounge.feature.home.R
import tv.lounge.feature.home.namesLanguage
import tv.lounge.feature.home.ownRoom
import tv.lounge.feature.home.palette
import tv.lounge.feature.home.quotedNames
import tv.lounge.feature.home.screensaver.words
import tv.lounge.feature.home.search.SearchTitles
import tv.lounge.feature.home.search.heard
import tv.lounge.feature.home.search.listensHere
import tv.lounge.feature.home.sheets.SheetRow
import tv.lounge.feature.home.sheets.WHOLE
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

/** Names the turns with the model, so the words of each can be asked for by name. */
private val TURNS = java.util.concurrent.atomic.AtomicLong()

/** How often the words written so far are read while the model answers. */
private const val SAID_EVERY_MS = 120L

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

    // The home's own words for each, after the mark that says Ask AI did it.
    override fun tidied(what: Tidy): String = resources.getString(
        R.string.ask_did_tv,
        resources.getString(
            when (what) {
                Tidy.PinToStage -> R.string.home_screen_pinned_stage
                Tidy.UnpinFromStage -> R.string.home_screen_unpinned_stage
                Tidy.PinApp -> R.string.home_screen_pinned_app
                Tidy.UnpinApp -> R.string.home_screen_unpinned_app
                Tidy.Hide -> R.string.home_screen_hidden
                Tidy.MarkWatched -> R.string.home_screen_marked_watched
            },
        ),
    )

    override fun themeSet(name: String): String = resources.getString(R.string.ask_did_theme, name)
    override fun kidsStarted(): String = resources.getString(R.string.kids_started)
}

/** The home's layout, themes and Kids mode, as Ask AI changes them. */
internal class LoungeAskHome(
    private val prefs: Prefs,
    private val resources: Resources,
    override val stage: Boolean,
    private val command: (LayoutCommand) -> Unit,
    /** Starts Kids mode, or says in a sentence why it did not start. */
    private val kidsMode: suspend () -> String?,
) : AskHome {
    override fun run(command: LayoutCommand) = this.command(command)

    override suspend fun themes(): List<String> = Prefs.Theme.entries.map { resources.getString(it.title) } + prefs.all.first().ownThemes.map { it.name }

    override suspend fun useTheme(name: String): String? {
        fun same(a: String, b: String) = a.filter { it.isLetterOrDigit() }.equals(b.filter { it.isLetterOrDigit() }, ignoreCase = true)
        // One of the person's own comes first, since they may have named it after a built-in one.
        prefs.all.first().ownThemes.firstOrNull { same(it.name, name) }?.let { own ->
            prefs.useOwnTheme(own.id)
            return own.name
        }
        val builtIn = Prefs.Theme.entries.firstOrNull { same(resources.getString(it.title), name) || same(it.name, name) } ?: return null
        prefs.setTheme(builtIn)
        return resources.getString(builtIn.title)
    }

    override suspend fun room(): OwnRoom = prefs.all.first().let { it.ownTheme?.ownRoom() ?: OwnRoom.nearest(it.palette()) }

    override suspend fun makeTheme(room: OwnRoom, name: String?): String? {
        val ui = prefs.all.first()
        // Only the theme Ask AI made itself is changed where it is, and only while it is in use.
        // One the person made or has changed since is theirs, and a new one is made beside it.
        val mine = ui.ownTheme?.takeIf { it.id == ui.askTheme }
        if (mine != null) {
            if (!prefs.changeOwnTheme(mine.id, byAsk = true) { it.copy(room = room.spec, name = name ?: it.name) }) return null
            return prefs.all.first().ownThemes.firstOrNull { it.id == mine.id }?.name
        }
        val id = Prefs.OwnTheme.freeId(ui.ownThemes) ?: return null
        val made = Prefs.OwnTheme(id, name ?: resources.getString(R.string.own_theme_default_name, id.toInt()), room.spec)
        return if (prefs.addOwnTheme(made, use = true, byAsk = true)) Prefs.OwnTheme.named(made.name) else null
    }

    override val kids: Boolean get() = true

    override suspend fun startKids() {
        kidsMode()?.let { throw IllegalStateException(it) }
    }
}

/** An answer as a phone that asked the question is told it. */
private fun AskAnswer.forPhone(question: String, model: String?): String {
    val (kind, words, titles) = when (this) {
        is AskAnswer.Told -> Triple("told", words, emptyList())
        is AskAnswer.Here -> Triple("here", words, things.map { it.tile.title })
        is AskAnswer.Did -> Triple("did", words, emptyList())
        is AskAnswer.Open -> Triple("opened", "", things.map { it.tile.title })
        is AskAnswer.Confirm -> Triple("asks", "", emptyList())
        is AskAnswer.Failed -> Triple("failed", why.orEmpty(), emptyList())
    }
    return JSONObject().put("question", question).put("kind", kind).put("words", words).put("titles", JSONArray(titles)).put("model", model ?: JSONObject.NULL).toString()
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
    /** With [undo], Back takes back what was done while the words are in the corner. */
    onDone: (open: List<Tile>, say: String?, undo: LayoutCommand?) -> Unit,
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
        names = namesLanguage(),
    )
    val language = stringResource(DesignR.string.language_tag)
    // The core's calls block and cannot be stopped, so they run apart from the panel: a question
    // given up is let go of at once, and its answer is dropped when it comes.
    val apart = remember { CoroutineScope(SupervisorJob() + Dispatchers.IO) }
    // The words the model has written so far in the turn under way.
    var saying by remember(ask) { mutableStateOf("") }
    val session = remember(ask) {
        AskSession(
            chat = { request ->
                val turn = "turn-" + TURNS.incrementAndGet()
                saying = ""
                coroutineScope {
                    val follow = launch(Dispatchers.IO) {
                        while (true) {
                            delay(SAID_EVERY_MS)
                            core.chatSaid(turn)?.let { saying = it }
                        }
                    }
                    try {
                        apart.async { core.chatTurn(request, turn).fold({ Result.success(it) }, { Result.failure(IllegalStateException(it.reason)) }) }.await()
                    } finally {
                        follow.cancel()
                        // What one turn wrote is not shown under the next step or the next question.
                        saying = ""
                    }
                }
            },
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
            home = LoungeAskHome(
                prefs,
                resources,
                stage = uiPrefs.showStage,
                command = { core.command(it) },
                kidsMode = { withContext(Dispatchers.IO) { core.startKids() }.fold({ null }, { it.reason }) },
            ),
        )
    }
    val asking = rememberUpdatedState(ask)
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
                onDone(things.map { it.tile }, if (switched.isEmpty()) null else resources.getString(R.string.ask_switched, quotedNames(resources, switched)), null)
            },
            // A tile the person pressed themselves needs no word about who pressed it.
            onPressed = { thing -> onDone(listOf(thing.tile), null, null) },
            onDid = { words, undo -> onDone(emptyList(), words, undo) },
            saying = { saying },
            // A phone that asked this question is waiting for what the TV shows.
            onAnswered = { said, answer -> apart.launch { core.askAnswered(answer.forPhone(said, session.model)) } },
            // A question given up is told as one that failed, unless the same words are being asked again.
            onGivenUp = { said -> if (asking.value === ask || asking.value.heard != said) apart.launch { core.askAnswered(AskAnswer.Failed(null).forPhone(said, null)) } },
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
