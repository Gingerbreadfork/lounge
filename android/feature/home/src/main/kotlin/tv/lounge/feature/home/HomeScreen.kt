package tv.lounge.feature.home

import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeoutOrNull
import android.content.Intent
import android.content.res.Resources
import androidx.annotation.StringRes
import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.foundation.background
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.isSpecified
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.onSubscription
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import tv.lounge.core.CoreClient
import tv.lounge.core.HomeSnapshot
import tv.lounge.core.StageSpotlight
import tv.lounge.core.Tile
import tv.lounge.core.reason
import tv.lounge.platform.R as PlatformR
import tv.lounge.design.FieldSleep
import tv.lounge.design.LightField
import tv.lounge.design.LocalLightState
import tv.lounge.design.LoungeTheme
import tv.lounge.design.LoungeToastHost
import tv.lounge.design.RoomLights
import tv.lounge.design.ToastController
import tv.lounge.design.sounds
import tv.lounge.platform.AndroidPlatform
import tv.lounge.platform.NoNotifications
import tv.lounge.platform.NotificationSource
import tv.lounge.platform.Prefs
import tv.lounge.platform.RemoteButtons
import tv.lounge.platform.UiCommand
import kotlin.math.roundToInt
import tv.lounge.feature.home.about.plainVersion
import tv.lounge.feature.home.about.shown
import tv.lounge.feature.home.about.updateNotice
import tv.lounge.feature.home.ask.AskWatch
import tv.lounge.feature.home.ask.readAsk
import tv.lounge.feature.home.kids.KidsLayer
import tv.lounge.feature.home.notifications.NotificationWords
import tv.lounge.feature.home.notifications.NotificationsShown
import tv.lounge.feature.home.notifications.shownNotifications
import tv.lounge.feature.home.screensaver.FlatBackdrop
import tv.lounge.feature.home.screensaver.LiveBackdrop
import tv.lounge.feature.home.screensaver.ShaderStyle
import tv.lounge.feature.home.screensaver.ShaderStyles
import tv.lounge.feature.home.screensaver.nameIn
import tv.lounge.feature.home.screensaver.words
import tv.lounge.feature.home.search.listensHere
import tv.lounge.feature.home.search.rememberVoiceSearch
import tv.lounge.feature.home.settings.Access
import tv.lounge.feature.home.settings.SettingsSection
import tv.lounge.feature.home.settings.FollowSoundChoice
import tv.lounge.feature.home.stage.StageCollapsedHeight
import tv.lounge.feature.home.stage.StageExpandedHeight
import tv.lounge.feature.home.stage.StageView
import tv.lounge.feature.home.tv.accessoryBatteries
import tv.lounge.feature.home.tv.canStartWith
import tv.lounge.feature.home.tv.label
import tv.lounge.feature.home.tv.networkSettingsIntent
import tv.lounge.feature.home.tv.rememberOffline
import tv.lounge.feature.home.tv.rememberSoundOutput
import tv.lounge.feature.home.tv.soundChoiceIntent
import tv.lounge.feature.home.tv.starts
import tv.lounge.feature.home.tv.tvSettingsIntent

private const val IDLE_AFTER_MS = 20_000L

/** How long after a control is pressed in search its plugin is asked again, once the press has had time to show. */
private const val SEARCH_AGAIN_AFTER_MS = 900L

/** Set once per process: the lamp warms up on a cold start only, not on every return home. */
private var lampLit = false

/**
 * The home screen: top bar, Stage, rows, and the overlays, over the light field.
 * One screen, one job (DESIGN.md §2).
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun HomeScreen(
    core: CoreClient,
    platform: AndroidPlatform,
    prefs: Prefs,
    uiPrefs: Prefs.UiPrefs,
    power: tv.lounge.power.PowerSetup,
    updates: tv.lounge.update.UpdateManager,
    notifications: NotificationSource = NoNotifications,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    // What the top bar and the panel show of the TV's notifications. Held as a flow, so one
    // coming or going recomposes those two and not the home.
    val notices = remember(notifications, prefs) {
        combine(notifications.posted, prefs.notifications) { posted, p -> shownNotifications(posted, p) }
            .stateIn(scope, SharingStarted.Eagerly, NotificationsShown())
    }
    val snapshots = core.snapshots.collectAsStateWithLifecycle()
    val snapshot by snapshots
    val tierA = LoungeTheme.visuals.tierA
    val state = remember { HomeState(tierA) }
    state.kids = snapshot.kids
    val toasts = remember { ToastController() }
    val light = LocalLightState.current
    val motion = LoungeTheme.motion
    val liveBackdrops = LoungeTheme.visuals.shaderWallpaper && !motion.reducedMotion
    val uiSounds = LoungeTheme.sounds
    // The sounds arrive after the first frame, so the setting is applied again when they do.
    FollowSoundChoice(uiSounds, uiPrefs)

    var composedOnce by remember { mutableStateOf(false) }
    SideEffect {
        if (!composedOnce) {
            composedOnce = true
            android.util.Log.i("Lounge", "startup: home composed at +${android.os.SystemClock.uptimeMillis() - startupReference()} ms after activity start")
        }
    }

    // The lamp warms up: content is there from the first frame, only the light ramps in.
    LaunchedEffect(Unit) {
        if (lampLit || motion.reducedMotion) {
            light.warmth = 1f
            return@LaunchedEffect
        }
        lampLit = true
        light.warmth = 0f
        animate(0f, 1f, animationSpec = motion.lamp()) { v, _ -> light.warmth = v }
    }
    LaunchedEffect(Unit) {
        snapshotFlow { state.lastInputAt }.collectLatest {
            delay(IDLE_AFTER_MS)
            state.idle = true
        }
    }
    // Coming back from another app counts as input; the Home key that brings Lounge back never reaches Compose.
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { state.backInFront() }
    // The core writes times as the TV's clock shows them; the setting may have changed while away.
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) {
        val is24Hour = android.text.format.DateFormat.is24HourFormat(context)
        scope.launch(Dispatchers.IO) { core.setClock24h(is24Hour) }
    }
    // The core and the plugins write in the language the screen is shown in.
    val language = stringResource(tv.lounge.design.R.string.language_tag)
    LaunchedEffect(language) { withContext(Dispatchers.IO) { core.setLocale(language) } }
    // First run: the persisted snapshot paints first, then the setup steps come up over it. Until
    // they are finished they come back whenever nothing else is open.
    val onboardingDone = rememberUpdatedState(uiPrefs.onboardingDone)
    var setupFinished by remember { mutableStateOf(false) }
    LaunchedEffect(uiPrefs.loaded, uiPrefs.onboardingDone, state.overlay == Overlay.None) {
        if (uiPrefs.loaded && !uiPrefs.onboardingDone && !setupFinished && state.overlay == Overlay.None) {
            delay(900)
            state.overlay = Overlay.Onboarding
        }
    }
    // Followed as a flow: read here, the room going quiet would recompose the whole home.
    LaunchedEffect(light) { snapshotFlow { state.idle }.collect { light.idle = it } }
    RoomLights(light)
    AskWatch(core, state)
    KeepNeverStopped()
    val overlay = state.overlay
    val menu = overlay as? Overlay.TileMenu
    val voice = overlay as? Overlay.Voice
    // A menu opened from a search result keeps Search open beneath it, and so does the listening panel.
    val searchOpen = overlay == Overlay.Search || menu?.under == Overlay.Search || voice?.under == Overlay.Search
    val allAppsOpen = overlay == Overlay.AllApps || menu?.under == Overlay.AllApps || Overlay.AllApps in state.sheetTrail
    val homeMenu = menu?.takeIf { it.under == Overlay.None }
    val saverShown = overlay == Overlay.Ambient || overlay == Overlay.AmbientPreview
    val opaqueOverlay = searchOpen || allAppsOpen || state.inSetup || saverShown
    FieldSleep(light, { state.lastInputAt }, opaqueOverlay)
    // Rows off screen are built in idle time and every row is kept once built, so neither the
    // proscenium nor a move between rows composes a row in the middle of a frame.
    val rowIdsNow = rememberUpdatedState(remember(snapshot.rows) { snapshot.rows.map { it.id } })
    val rowsAhead = rememberRowsAhead { rowIdsNow.value }
    val listState = rememberLazyListState(prefetchStrategy = rowsAhead)
    // Rows asked for while the window was hidden are never built, so once a frame has been drawn
    // in front they are asked for again.
    val homeOwner = LocalLifecycleOwner.current
    LaunchedEffect(homeOwner, rowsAhead) {
        homeOwner.lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            withFrameNanos { }
            rowsAhead.resume()
        }
    }
    // A row that arrives at the top while the Stage is up (an update notice) must show at the
    // top: the list would otherwise keep its first row in place and hide the new one above it.
    val firstRowId = snapshot.rows.firstOrNull()?.id
    LaunchedEffect(firstRowId) {
        if (firstRowId != null && state.region != FocusRegion.Rows && listState.firstVisibleItemIndex <= 1) listState.scrollToItem(0)
    }

    fun say(text: String) = toasts.show(text)

    fun say(@StringRes text: Int, vararg places: Any) = toasts.show(context.getString(text, *places))

    // A choice the TV had no room to save is told, since what was chosen stays as it was.
    LaunchedEffect(Unit) { Prefs.unsaved.collect { say(PlatformR.string.android_platform_settings_not_saved) } }

    // The notice of a new version, before it is installed and after.
    val notesSeen = rememberUpdatedState(if (uiPrefs.loaded) uiPrefs.notesSeen else null)
    LaunchedEffect(updates) {
        // Notification access given before it covered notifications does not turn them on: the person is told where to.
        if (prefs.settleNotifications(hasNotificationAccess(context))) say(NotificationWords.OFFERED)
        val here = plainVersion(updates.currentVersion).takeIf { withContext(Dispatchers.IO) { updates.cameAsUpdate() } }
        combine(updates.state, updates.mode, snapshotFlow { notesSeen.value }) { s, mode, seen -> updateNotice(s, mode, here.takeIf { seen != null && seen != here }) }
            .distinctUntilChanged()
            .collect { core.setUpdateNotice(it) }
    }

    // What the updater says before it hands over to one of Android's screens.
    LaunchedEffect(updates) { updates.hints.collect { say(it) } }

    // Counts the times search should ask the plugins again for the query it has.
    var searchAgain by remember { mutableIntStateOf(0) }

    /** Core actions run off the main thread: a plugin may take a moment to answer. */
    fun perform(action: String, title: String, pressed: String? = null) {
        scope.launch {
            withContext(Dispatchers.IO) { core.perform(action) }
                .onSuccess { done -> done.say?.let { say(it) } }
                .onFailure { e ->
                    pressed?.let { state.pending.forget(it) }
                    say(friendlyError(context.resources, e, title))
                }
        }
    }

    fun close() {
        uiSounds?.close()
    }

    val stageShown = rememberUpdatedState(uiPrefs.showStage)
    val homeRows = rememberUpdatedState(snapshot.rows)
    // With no Stage and no rows yet, focus waits on the top bar for the first row.
    val awaitingRows = remember { mutableStateOf(false) }

    /**
     * Home means the Stage: expand it, bring the rows back to the top and move focus there. With
     * the Stage turned off in Settings, home is the first tile of the first row.
     */
    fun goToStage(snap: Boolean = false) {
        if (!stageShown.value) {
            val first = homeRows.value.firstOrNull()
            scope.launch {
                if (listState.firstVisibleItemIndex > 0 || listState.firstVisibleItemScrollOffset > 0) listState.scrollToItem(0)
                awaitingRows.value = first == null
                if (first == null) {
                    state.region = FocusRegion.TopBar
                    state.topBarFocus.requestWhenReady()
                } else {
                    state.region = FocusRegion.Rows
                    state.startRowsOver(first.id)
                    state.focusedTileIndex = 0
                    state.focusRow(first)
                }
            }
            return
        }
        state.region = FocusRegion.Stage
        state.focusedRowId = null
        scope.launch { state.focusStrip() }
        if (listState.firstVisibleItemIndex > 0 || listState.firstVisibleItemScrollOffset > 0) {
            scope.launch { if (snap) listState.scrollToItem(0) else listState.animateScrollToItem(0) }
        }
    }

    // The top bar says when the TV has no network, on a TV with a screen to mend that.
    val networkSettings = remember { networkSettingsIntent(context) ?: tvSettingsIntent(context) }
    val noNetwork = rememberOffline()
    fun offline() = networkSettings != null && noNetwork.value

    // The first few times the home is used, a row says that holding OK opens a tile's options: once
    // each time Lounge starts, when focus has rested on a tile that has some. Settings turns it off.
    val hintedRow = remember { mutableStateOf<String?>(null) }
    HoldHint(state, uiPrefs, snapshot.rows, prefs, hintedRow)
    StartsWith(uiPrefs, snapshot, overlayOpen = { state.overlay != Overlay.None }, perform = { action, title -> perform(action, title) })
    SideEffect { holdTimeMs = uiPrefs.holdTime.ms }
    WordsOnComingForward { say(it) }

    // The top bar names a Bluetooth device while the sound goes to it and not into the room.
    val sound = rememberSoundOutput()
    fun soundThrough(): String? = sound.value?.takeIf { it.wireless }?.label(context.resources)

    val tvControlsShown = rememberUpdatedState(power.hasTvControls && uiPrefs.showTvControls)

    /**
     * Whether [button] is a top-bar chip that has left with what it showed, or a button turned
     * off. Kids mode takes all but Now playing with it, and the guide goes with the last channel.
     */
    fun chipGone(button: FocusRequester?): Boolean =
        (button === state.topBar.tvControls && (snapshot.kids || !tvControlsShown.value)) ||
            (button === state.topBar.guide && (snapshot.kids || (snapshot.rows + snapshot.hiddenRows).none { it.id == "live" })) ||
            (button === state.topBar.nowPlaying && snapshot.nowPlaying == null) ||
            (button === state.topBar.notifications && (snapshot.kids || notices.value.list.isEmpty())) ||
            (button === state.topBar.offline && (snapshot.kids || !offline())) ||
            (button === state.topBar.sound && (snapshot.kids || soundThrough() == null))

    /** Focus back on the home where it was, or as near as the current rows allow. */
    suspend fun focusHome() {
        when (state.region) {
            FocusRegion.TopBar -> {
                // A chip leaves with what it showed; Settings sits where it was.
                val last = if (chipGone(state.topBar.last)) state.topBar.settings else state.topBar.last
                if (!last.requestWhenReady(6)) state.topBarFocus.requestWhenReady()
            }
            // The Stage may have been turned off since it last had focus.
            FocusRegion.Stage -> if (!stageShown.value) goToStage() else if (!(state.playbillFocused && state.playbillFocus.requestWhenReady(6))) state.focusStrip()
            FocusRegion.Rows -> {
                val rows = snapshot.rows
                val row = rows.firstOrNull { it.id == state.focusedRowId }
                when {
                    row != null && row.tiles.isNotEmpty() -> state.rowRequester(row.id, state.focusedTileIndex.coerceIn(0, row.tiles.lastIndex)).requestWhenReady()
                    rows.isNotEmpty() -> state.focusRow(rows.first())
                    else -> goToStage()
                }
            }
        }
    }

    fun clearOverlays() {
        state.pluginSheetRows.clear()
        state.overlay = Overlay.None
        state.opener = null
        state.sheetTrail.clear()
        state.sheetLeft = null
        state.pendingSearch = null
        state.pendingSpoken = false
        state.setupFromSettings = false
    }

    /** Opens [next] from the home, remembering what had focus so closing it can go back there. */
    fun openOverlay(next: Overlay, from: FocusRequester? = null) {
        if (from != null) {
            state.opener = from
        } else if (state.overlay == Overlay.None) {
            state.opener = state.currentFocus()
        }
        state.sheetTrail.clear()
        state.sheetLeft = null
        state.overlay = next
    }

    /** Closes whatever is open and hands focus back to what opened it (DESIGN.md §6.4). */
    fun closeOverlay(sound: Boolean = true) {
        if (sound) close()
        val back = state.opener?.let(state::whereNow)?.takeUnless { chipGone(it) }
        clearOverlays()
        scope.launch { if (back == null || !state.bringBack(back).requestWhenReady(6)) focusHome() }
    }

    // What is said goes to search as if typed, and search opens on what it found.
    val tvListens = rememberVoiceSearch(
        language = uiPrefs.language,
        onHeard = { words ->
            if (state.askHearsNext) {
                state.askHearsNext = false
                // Asked again from a question typed in Search, the answer comes up over Search as the first did.
                if (state.overlay == Overlay.Search) {
                    state.overlay = Overlay.Voice(Overlay.Search, state.topBar.voice, ask = true, heard = words)
                } else {
                    openOverlay(Overlay.Voice(Overlay.None, state.topBar.voice, ask = true, heard = words), state.topBar.voice)
                }
            } else {
                state.pendingSearch = words
                state.pendingSpoken = true
                if (state.overlay != Overlay.Search) openOverlay(Overlay.Search)
            }
        },
        onFailed = { say(R.string.home_screen_cant_listen) },
    )
    val listensHere = remember { listensHere(context) }
    // Lounge's own panel listens where the TV has a speech service, and the TV's own screen where it has not.
    val speak: ((FocusRequester) -> Unit)? = if (!listensHere && tvListens == null) {
        null
    } else {
        { from ->
            uiSounds?.open()
            // From the top bar the words go to Ask AI once it is on. Search keeps its own Speak.
            val ask = state.askReady && state.overlay != Overlay.Search
            if (listensHere) {
                state.overlay = Overlay.Voice(state.overlay.takeIf { it == Overlay.Search } ?: Overlay.None, from, ask = ask)
            } else {
                state.askHearsNext = ask
                tvListens?.invoke()
            }
        }
    }

    /** Back from a full page that a sheet or another page opened: to that one, or home when there was none. */
    fun backFrom(page: Overlay) {
        val previous = state.sheetTrail.removeLastOrNull()
        if (previous != null) {
            close()
            state.sheetLeft = page
            state.overlay = previous
        } else {
            closeOverlay()
        }
    }

    /** One sheet opening another: Back from [next] returns to the sheet that opened it. */
    fun openSheet(next: Overlay) {
        val current = state.overlay
        if (next.isSheet() && current.isSheet()) {
            val back = state.sheetTrail.lastIndexOf(next)
            if (back >= 0) {
                while (state.sheetTrail.size > back) state.sheetTrail.removeAt(state.sheetTrail.lastIndex)
                state.sheetLeft = current
            } else {
                state.sheetTrail += current
                state.sheetLeft = null
            }
        }
        state.overlay = next
    }

    fun perform(tile: Tile) {
        // A tile to read opens nothing, so nothing sounds.
        if (tile.action.isEmpty()) return
        // A control answers where it sits, so it ticks like a switch and does not sound like a door.
        if (tile.glyph != null && !tile.action.startsWith("control:")) {
            uiSounds?.tick()
            state.pending.pressed(tile)
            scope.launch {
                delay(PendingPresses.SETTLES_MS)
                state.pending.expire()
            }
            // A result from a plugin's search is not on the home, so the search is made again to bring its new state.
            if (state.overlay == Overlay.Search) {
                scope.launch {
                    delay(SEARCH_AGAIN_AFTER_MS)
                    searchAgain++
                }
            }
            perform(tile.action, tile.title, pressed = tile.id)
            return
        }
        uiSounds?.open()
        // The All apps tile opens a screen of this app's own; no need to go through the core for that.
        if (tile.action == "control:allapps") {
            openOverlay(Overlay.AllApps)
            return
        }
        // The notice that something was lost opens the page that puts it right.
        if (tile.action == "control:access") {
            openOverlay(Overlay.SettingsPage(SettingsSection.Access))
            return
        }
        // So does a suggested plugin: its page is where it is turned on and set up.
        if (tile.action.startsWith("control:plugin:")) {
            openOverlay(Overlay.PluginDetail(tile.action.removePrefix("control:plugin:")))
            return
        }
        perform(tile.action, tile.title)
    }

    // Text from the phone goes to Lounge's focused text field, and only while Lounge is in front.
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val typed = remember { MutableSharedFlow<String>(extraBufferCapacity = 8) }
    val phoneText = remember { PhoneText(typed) }
    // The phone is refused text while no field is open to take it.
    DisposableEffect(platform, phoneText) {
        platform.fieldOpen = { phoneText.fieldOpen }
        onDispose { platform.fieldOpen = { false } }
    }
    LaunchedEffect(Unit) {
        // The job of the remote button pressed last. A later press ends one still waiting.
        var buttonJob: Job? = null
        // What a remote button asked for before the home was here to hear of it is taken up now.
        platform.commands.onSubscription { platform.buttonWaits?.let { emit(it) } }.collect { cmd ->
            when (cmd) {
                is UiCommand.Toast -> say(cmd.message)
                UiCommand.InstallUpdate -> Unit
                UiCommand.OpenTvControls -> openOverlay(Overlay.TvControls)
                UiCommand.ToggleTvControls -> if (state.overlay == Overlay.TvControls) {
                    closeOverlay()
                } else if (!state.inSetup) {
                    uiSounds?.open()
                    openOverlay(Overlay.TvControls)
                }
                // From the phone: only while Lounge is in front with nothing open, or the screen would wait behind another app.
                UiCommand.OpenAllApps -> if (state.overlay == Overlay.None && lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) { uiSounds?.open(); openOverlay(Overlay.AllApps) }
                UiCommand.OpenPlugins -> if (state.overlay == Overlay.None && lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) { uiSounds?.open(); openOverlay(Overlay.Plugins) }
                UiCommand.OpenAccess -> if (state.overlay == Overlay.None && lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) { uiSounds?.open(); openOverlay(Overlay.SettingsPage(SettingsSection.Access)) }
                UiCommand.OpenUpdates -> if (state.overlay == Overlay.None && lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) { uiSounds?.open(); openOverlay(Overlay.Updates) }
                UiCommand.OpenWhatsNew -> if (state.overlay == Overlay.None && lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) { uiSounds?.open(); openOverlay(Overlay.WhatsNew()) }
                is UiCommand.OpenPlugin -> if (state.overlay == Overlay.None && lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) { uiSounds?.open(); openOverlay(Overlay.PluginDetail(cmd.id)) }
                // A plugin's own screens open over the home, or over the sheet a press was made in.
                is UiCommand.OpenPluginSheet -> if (!state.inSetup && lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) {
                    uiSounds?.open()
                    val next = Overlay.PluginSheet(cmd.plugin, cmd.id)
                    if (state.overlay.isSheet()) openSheet(next) else openOverlay(next)
                }
                is UiCommand.OpenLive -> if (!state.inSetup && lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) {
                    uiSounds?.open()
                    val next = Overlay.Live(cmd.plugin, cmd.title, cmd.url)
                    val under = state.overlay
                    if (under.isSheet()) {
                        // Back from the picture returns to the sheet it was opened from.
                        state.sheetTrail += under
                        state.sheetLeft = null
                        state.overlay = next
                    } else {
                        openOverlay(next)
                    }
                }
                is UiCommand.RequestPermission, is UiCommand.Key -> Unit
                is UiCommand.TypeText -> if (lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) typed.tryEmit(cmd.text)
                // A remote button given the job: Lounge has just come to the front, so it waits to be there.
                // It is taken up apart from the other commands, which do not wait on it. A Lounge
                // that never comes to the front listens to nothing.
                UiCommand.Listen -> if (platform.takeButton(cmd)) {
                    buttonJob?.cancel()
                    buttonJob = scope.launch {
                        withTimeoutOrNull(4_000) { lifecycle.currentStateFlow.first { it.isAtLeast(Lifecycle.State.RESUMED) } } ?: return@launch
                        if (state.inSetup || state.overlay is Overlay.Voice) return@launch
                        // Read afresh: just after a start the home may not have heard yet that Ask AI is on.
                        state.readAsk(core)
                        clearOverlays()
                        // A TV that cannot listen still takes a typed question, in Search.
                        speak?.invoke(state.topBar.voice) ?: openOverlay(Overlay.Search)
                    }
                }
                // A remote button given to All apps, taken up as Listen is. Kids mode has no such screen.
                UiCommand.AllAppsFromButton -> if (platform.takeButton(cmd)) {
                    buttonJob?.cancel()
                    buttonJob = scope.launch {
                        withTimeoutOrNull(4_000) { lifecycle.currentStateFlow.first { it.isAtLeast(Lifecycle.State.RESUMED) } } ?: return@launch
                        // Kids mode ended while Lounge was out of sight reaches the home a frame or two after it is back.
                        withTimeoutOrNull(1_000) { while (state.kids != core.snapshots.value.kids) withFrameNanos { } }
                        if (state.inSetup || state.kids) return@launch
                        state.touched()
                        val menu = state.overlay as? Overlay.TileMenu
                        when {
                            state.overlay == Overlay.AllApps -> Unit
                            // An app's menu over All apps closes as Back closes it, with focus back on the app.
                            menu?.under == Overlay.AllApps -> {
                                state.overlay = menu.under
                                state.bringBack(menu.returnFocus).requestWhenReady(6)
                            }
                            else -> {
                                uiSounds?.open()
                                clearOverlays()
                                openOverlay(Overlay.AllApps)
                            }
                        }
                    }
                }
                // A question from the phone is answered on the TV, as one typed in Search is.
                is UiCommand.Ask -> scope.launch {
                    state.readAsk(core)
                    if (state.askReady && !state.inSetup) {
                        clearOverlays()
                        state.overlay = Overlay.Voice(Overlay.None, state.topBar.voice, ask = true, heard = cmd.question, typed = true, asking = ++state.phoneAsks)
                        state.openedFromPhone(lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED))
                    }
                }
                is UiCommand.Search -> {
                    state.pendingSearch = cmd.query
                    if (state.overlay != Overlay.Search) openOverlay(Overlay.Search)
                    state.openedFromPhone(lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED))
                }
                // Home from another app: the rows are already home when the window appears. After
                // a while away the Stage opens on its first tile again (DESIGN.md 6.4).
                UiCommand.GoHome -> {
                    state.touched()
                    // What the phone opened behind another app is what this press comes to see.
                    if (state.homeComesToSee()) return@collect
                    if (!state.homeKeepsPlace()) {
                        state.stageTileId = null
                        state.stageIndex = 0
                        state.stageChosen = false
                        state.startRowsOver()
                    }
                    if (!state.inSetup || onboardingDone.value) {
                        clearOverlays()
                        goToStage(snap = true)
                    } else {
                        // Setup steps not yet finished stay up at the step reached, without the sheet that was over them.
                        state.sheetTrail.clear()
                        state.sheetLeft = null
                        state.overlay = Overlay.Onboarding
                    }
                }
            }
        }
    }

    fun openMenu(tile: Tile, rowId: String, anchor: Rect, returnFocus: FocusRequester) {
        if (!hasMenu(tile)) return
        // Someone who has held OK needs no more telling.
        hintedRow.value = null
        if (uiPrefs.holdHintsLeft > 0) scope.launch { prefs.useHoldHint(learned = true) }
        val resolved = if (anchor != Rect.Zero) anchor else if (light.center.isSpecified) {
            Rect(light.center.x - 100f, light.center.y - 60f, light.center.x + 100f, light.center.y + 60f)
        } else {
            Rect.Zero
        }
        val under = when (state.overlay) {
            Overlay.Search, Overlay.AllApps -> state.overlay
            else -> Overlay.None
        }
        state.overlay = Overlay.TileMenu(tile, rowId, resolved, returnFocus, under)
    }

    val hasStrip = uiPrefs.showStage && snapshot.stage.strip.isNotEmpty()
    val nowPlaying = snapshot.nowPlaying
    LaunchedEffect(nowPlaying == null) {
        if (nowPlaying == null && state.overlay == Overlay.NowPlaying) closeOverlay(sound = false)
    }

    // A tile hidden or unpinned while it had focus leaves its row: focus moves to its neighbour,
    // or to the row that took its place.
    val rowIds = remember { arrayOf(emptyList<String>()) }
    suspend fun placeRowFocus(before: List<String>) {
        val rowId = state.focusedRowId ?: return
        val tileId = state.focusedTileId ?: return
        when (val next = rowFocusAfter(before, snapshot.rows, rowId, tileId, state.focusedTileIndex)) {
            // Still there, perhaps elsewhere in its row: the index follows it, and the row
            // scrolls to it if it moved out of view.
            is RowFocus.Stays -> {
                state.focusedTileIndex = next.index
                val list = state.rowListState(rowId)
                if (list.layoutInfo.visibleItemsInfo.none { it.key == tileId }) list.scrollToItem(next.index)
            }
            // The new tile is named first, so the way back in is open to it.
            is RowFocus.Neighbour -> {
                state.focusedTileId = snapshot.rows.firstOrNull { it.id == rowId }?.tiles?.getOrNull(next.index)?.id
                state.rowRequester(rowId, next.index).requestWhenReady()
            }
            is RowFocus.NextRow -> {
                state.focusedTileId = null
                snapshot.rows.firstOrNull { it.id == next.rowId }?.let { state.focusRow(it) }
            }
            RowFocus.Stage -> {
                state.focusedTileId = null
                goToStage()
            }
        }
    }

    /** Whether the row tile that has focus has just left its row, leaving focus nowhere. */
    fun focusedTileGone(): Boolean {
        val id = state.focusedTileId ?: return false
        val row = snapshot.rows.firstOrNull { it.id == state.focusedRowId }
        return row == null || row.tiles.none { it.id == id }
    }
    LaunchedEffect(snapshot) {
        val before = rowIds[0]
        rowIds[0] = snapshot.rows.map { it.id }
        if (state.overlay != Overlay.None) return@LaunchedEffect state.followTile(before, snapshot.rows)
        when (state.region) {
            FocusRegion.Rows -> placeRowFocus(before)
            FocusRegion.Stage -> {
                val strip = snapshot.stage.strip
                if (state.playbillFocused || strip.isEmpty()) return@LaunchedEffect
                // Until the viewer moves along the strip, focus stays on its first tile, which may
                // be one that has just arrived ahead of the focused one.
                if (!state.stageChosen) {
                    state.stripRequester(0).requestWhenReady()
                    return@LaunchedEffect
                }
                val id = state.stageTileId ?: return@LaunchedEffect
                if (strip.any { it.id == id }) return@LaunchedEffect
                state.stripRequester(state.stageIndex.coerceIn(0, strip.lastIndex)).requestWhenReady()
            }
            FocusRegion.TopBar -> if (chipGone(state.topBar.last)) focusHome()
        }
    }

    // The panel leaves with the last notification, a page whose notification has gone gives way
    // to the list, and focus left on the chip moves along the bar.
    LaunchedEffect(notices) {
        notices.collect { now ->
            val open = state.overlay
            when (panelAfter(open, now.list.map { it.key })) {
                PanelChange.Close -> closeOverlay(sound = false)
                PanelChange.ToList -> {
                    state.sheetTrail.removeLastOrNull()
                    state.sheetLeft = open
                    state.overlay = Overlay.Notifications
                }
                PanelChange.Stay -> if (open == Overlay.None && state.region == FocusRegion.TopBar && chipGone(state.topBar.last)) focusHome()
            }
        }
    }
    // The chip for a missing network leaves when one is back, and focus left on it moves along the bar.
    LaunchedEffect(Unit) {
        snapshotFlow { noNetwork.value }.collect {
            if (state.overlay == Overlay.None && state.region == FocusRegion.TopBar && chipGone(state.topBar.last)) focusHome()
        }
    }
    // The same for the chip that names a Bluetooth device, when the sound comes back to the room.
    LaunchedEffect(Unit) {
        snapshotFlow { sound.value }.collect {
            if (state.overlay == Overlay.None && state.region == FocusRegion.TopBar && chipGone(state.topBar.last)) focusHome()
        }
    }
    // TV controls turned off from the phone take the button from under the focus.
    WhenTurnedOff(tvControlsShown.value) {
        if (state.overlay == Overlay.None && state.region == FocusRegion.TopBar && chipGone(state.topBar.last)) focusHome()
    }
    // What is listed when the panel opens, and whatever arrives while it is open, has been seen.
    val panelOpen = overlay == Overlay.Notifications || overlay is Overlay.NotificationDetail
    LaunchedEffect(panelOpen) {
        if (!panelOpen) return@LaunchedEffect
        prefs.setNotificationsSeenAt(System.currentTimeMillis())
        try {
            awaitCancellation()
        } finally {
            withContext(NonCancellable) { prefs.setNotificationsSeenAt(System.currentTimeMillis()) }
        }
    }

    // One for as long as the home is there, so the parts holding it are not composed again for
    // its sake. What each of its actions does is set afresh, since they read what this pass saw.
    val home = remember(toasts, context) { HomeActions(toasts, context) }
    home.onPerform = { perform(it) }
    home.onAct = { action, title -> perform(action, title) }
    home.onClose = { close() }
    home.onOpenOverlay = { next, from -> openOverlay(next, from) }
    home.onCloseOverlay = { sound -> closeOverlay(sound) }
    home.onOpenSheet = { openSheet(it) }
    home.onBackFrom = { backFrom(it) }
    home.onOpenMenu = { tile, rowId, anchor, returnFocus -> openMenu(tile, rowId, anchor, returnFocus) }
    home.onGoToStage = { goToStage() }
    home.onFocusHome = { focusHome() }
    home.onClearOverlays = { clearOverlays() }
    home.onShownAgain = { tileId, rowId -> state.focusShownAgain(tileId, rowId, listState) { snapshot } }

    // While an anchored menu is open the room dims around its tile (the rows dim their tiles).
    val roomAlpha = animateFloatAsState(if (homeMenu != null) 0.5f else 1f, motion.settle(), label = "roomAlpha")
    val focusManager = LocalFocusManager.current

    Box(
        Modifier
            .fillMaxSize()
            .onKeyEvent { e ->
                // A d-pad move that finds nothing stays where it is. Left to Compose, a failed
                // search clears focus and starts over from the first element, which from the last
                // row looked like a loop back to the top.
                val direction = when (e.key) {
                    Key.DirectionUp -> FocusDirection.Up
                    Key.DirectionDown -> FocusDirection.Down
                    Key.DirectionLeft -> FocusDirection.Left
                    Key.DirectionRight -> FocusDirection.Right
                    else -> null
                }
                if (direction != null && e.type == KeyEventType.KeyDown) {
                    focusManager.moveFocus(direction)
                    true
                } else {
                    false
                }
            }
            .focusProperties {
                onEnter = {
                    if (hasStrip && state.overlay == Overlay.None && state.region == FocusRegion.Stage) {
                        // The strip cannot take focus in the frame its focused tile leaves, and focus
                        // would go on to the top bar, so it is asked again.
                        if (!runCatching { state.stripFocus().requestFocus() }.getOrDefault(false)) {
                            cancelFocusChange()
                            scope.launch { if (!state.focusStrip()) state.topBarFocus.requestWhenReady() }
                        }
                    } else if (state.overlay == Overlay.None && state.region == FocusRegion.Rows && focusedTileGone()) {
                        // A focused tile that left its row would let focus come back in at the top
                        // bar; it goes to the tile's neighbour instead.
                        cancelFocusChange()
                        scope.launch { placeRowFocus(rowIds[0]) }
                    }
                }
            }
            .focusGroup()
            .onPreviewKeyEvent { e ->
                if (e.type == KeyEventType.KeyDown) {
                    state.touched()
                    state.lastKeyAt = System.currentTimeMillis()
                    state.behindAt = 0L
                    uiSounds?.repeating = e.nativeKeyEvent.repeatCount > 0
                } else if (e.type == KeyEventType.KeyUp) {
                    uiSounds?.repeating = false
                }
                when {
                    home.undo.onKey(e, state.overlay) -> true
                    e.isBack() && state.overlay == Overlay.None -> {
                        if (e.type == KeyEventType.KeyUp) {
                            when (homeBack(state.region, state.playbillFocused)) {
                                // Already on the first tile of the first row with no Stage, the home is home.
                                HomeBack.ToStage -> if (stageShown.value || state.region != FocusRegion.Rows || state.focusedTileIndex != 0 || state.focusedRowId != snapshot.rows.firstOrNull()?.id) {
                                    close()
                                    goToStage()
                                }
                                HomeBack.ToStrip -> scope.launch { state.focusStrip() }
                                HomeBack.Stay -> Unit
                            }
                        }
                        true
                    }
                    // A controller's Start searches and its Select opens Settings (DESIGN.md §11).
                    (e.key == Key.ButtonStart || e.key == Key.ButtonSelect) && state.overlay == Overlay.None -> {
                        if (e.type == KeyEventType.KeyUp) {
                            uiSounds?.open()
                            openOverlay(if (e.key == Key.ButtonStart) Overlay.Search else Overlay.QuickSettings)
                        }
                        true
                    }
                    else -> false
                }
            },
    ) {
        HomeBackdrop(core, uiPrefs.backdrop, liveBackdrops, flat = !motion.reducedMotion) { say(it) }

        HomeBody(
            home = home,
            state = state,
            snapshots = snapshots,
            uiPrefs = uiPrefs,
            listState = listState,
            notices = notices,
            roomAlpha = roomAlpha,
            tvControlsShown = tvControlsShown,
            offline = { offline() },
            networkSettings = networkSettings,
            soundThrough = { soundThrough() },
            speak = speak,
            hintedRow = hintedRow,
        )
        HomeOverlays(
            home = home,
            state = state,
            snapshots = snapshots,
            uiPrefs = uiPrefs,
            core = core,
            platform = platform,
            prefs = prefs,
            power = power,
            updates = updates,
            notifications = notifications,
            notices = notices,
            phoneText = phoneText,
            speak = speak,
            tvListens = tvListens,
            listensHere = listensHere,
            searchAgain = { searchAgain },
            sound = sound,
            onSetupDone = { setupFinished = true },
        )

        LoungeToastHost(toasts, Modifier.align(androidx.compose.ui.Alignment.BottomStart))
    }

    LaunchedEffect(hasStrip) {
        if (hasStrip && state.region == FocusRegion.Stage && state.overlay == Overlay.None) state.focusStrip()
    }
    // The Stage turned off while focus was on it, or before the first rows had come to take its place.
    LaunchedEffect(uiPrefs.showStage, snapshot.rows.isEmpty(), state.overlay == Overlay.None) {
        if (!uiPrefs.showStage && state.overlay == Overlay.None && (state.region == FocusRegion.Stage || awaitingRows.value)) goToStage()
    }
    // An empty home has no strip; its Start button takes focus instead, or the way out of Kids mode.
    val emptyHome = uiPrefs.showStage && snapshot.revision > 0uL && snapshot.stage.spotlights.isEmpty()
    LaunchedEffect(emptyHome, snapshot.kids) {
        if (emptyHome && state.region == FocusRegion.Stage && state.overlay == Overlay.None) state.focusEmptyStage()
    }

    // Any Back the UI didn't consume still means "home": never let it reach the Activity.
    BackHandler(enabled = true) {
        if (state.overlay == Overlay.None) goToStage() else closeOverlay()
    }
    KidsLayer(state, snapshot, core, { say(it) }) { closeOverlay() }
}

/**
 * What the parts of the home screen ask of it: words to say, things to open and close, and
 * where focus goes. The home screen keeps one and sets what each action does as it composes.
 */
internal class HomeActions(private val toasts: ToastController, private val context: android.content.Context) {
    var onPerform: (Tile) -> Unit = {}
    var onAct: (action: String, title: String) -> Unit = { _, _ -> }
    var onClose: () -> Unit = {}
    var onOpenOverlay: (Overlay, FocusRequester?) -> Unit = { _, _ -> }
    var onCloseOverlay: (sound: Boolean) -> Unit = {}
    var onOpenSheet: (Overlay) -> Unit = {}
    var onBackFrom: (Overlay) -> Unit = {}
    var onOpenMenu: (Tile, String, Rect, FocusRequester) -> Unit = { _, _, _, _ -> }
    var onGoToStage: () -> Unit = {}
    var onFocusHome: suspend () -> Unit = {}
    var onClearOverlays: () -> Unit = {}
    var onShownAgain: suspend (tileId: String?, rowId: String) -> Unit = { _, _ -> }

    /** What Back takes back for the moment, if anything. */
    val undo = UndoOffer(toasts)

    fun say(text: String) = toasts.show(text)

    fun say(@StringRes text: Int, vararg places: Any) = toasts.show(context.getString(text, *places))

    /** Does what OK on [tile] does. */
    fun perform(tile: Tile) = onPerform(tile)

    /** Runs a core action, saying why under [title] when it fails. */
    fun perform(action: String, title: String) = onAct(action, title)

    /** The sound of something closing. */
    fun close() = onClose()

    fun openOverlay(next: Overlay, from: FocusRequester? = null) = onOpenOverlay(next, from)

    fun closeOverlay(sound: Boolean = true) = onCloseOverlay(sound)

    fun openSheet(next: Overlay) = onOpenSheet(next)

    fun backFrom(page: Overlay) = onBackFrom(page)

    fun openMenu(tile: Tile, rowId: String, anchor: Rect, returnFocus: FocusRequester) = onOpenMenu(tile, rowId, anchor, returnFocus)

    fun goToStage() = onGoToStage()

    suspend fun focusHome() = onFocusHome()

    /** Gives focus back to what opened an overlay, or to the home when that has gone and nothing else is open. */
    suspend fun focusBack(opener: FocusRequester, under: Overlay) {
        if (!opener.requestWhenReady(6) && under == Overlay.None) focusHome()
    }

    fun clearOverlays() = onClearOverlays()

    /** Gives focus to the tile [tileId], or to its row, once Back has brought it back to the home. */
    suspend fun shownAgain(tileId: String?, rowId: String) = onShownAgain(tileId, rowId)
}

/** The home itself: the top bar, and under it the rows with the Stage over them. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun HomeBody(
    home: HomeActions,
    state: HomeState,
    /** What is on the home, read through its state so a key press sees the newest. */
    snapshots: State<HomeSnapshot>,
    uiPrefs: Prefs.UiPrefs,
    listState: LazyListState,
    notices: StateFlow<NotificationsShown>,
    roomAlpha: State<Float>,
    tvControlsShown: State<Boolean>,
    offline: () -> Boolean,
    networkSettings: Intent?,
    soundThrough: () -> String?,
    speak: ((FocusRequester) -> Unit)?,
    hintedRow: State<String?>,
) {
    val snapshot by snapshots
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val light = LocalLightState.current
    val uiSounds = LoungeTheme.sounds
    val nowPlaying = snapshot.nowPlaying
    val firstRowId = snapshot.rows.firstOrNull()?.id
    val toStage = {
        if (!state.covered) {
            uiSounds?.tick()
            home.goToStage()
        }
    }
    val holdHint = stringResource(R.string.rows_hold_hint)
    val hintsOn = rememberUpdatedState(uiPrefs.holdHints)
    // The rows read the open menu through this, so opening one recomposes only the tile it came from.
    val heldHomeMenu: () -> Overlay.TileMenu? = { (state.overlay as? Overlay.TileMenu)?.takeIf { it.under == Overlay.None } }
    Column(Modifier.fillMaxSize()) {
        TopBar(
            showTvControls = tvControlsShown.value,
            showGuide = !snapshot.kids && (snapshot.rows + snapshot.hiddenRows).any { it.id == "live" },
            nowPlaying = nowPlaying,
            besideClock = snapshot.besideClock,
            notifications = notices,
            offline = { offline() },
            focus = state.topBar,
            // Down lands on the Stage's strip, or with no Stage on the first row, where it last was.
            downFocus = {
                val first = snapshot.rows.firstOrNull()
                when {
                    uiPrefs.showStage -> state.stripFocus()
                    first == null -> FocusRequester.Default
                    else -> state.rowEntryRequester(first)
                }
            },
            onFocused = { state.focusCame(FocusRegion.TopBar); light.clear() },
            onSearch = { uiSounds?.open(); home.openOverlay(Overlay.Search) },
            onVoice = speak?.let { listen -> { listen(state.topBar.voice) } },
            askAi = state.askReady,
            onTvControls = { uiSounds?.open(); home.openOverlay(Overlay.TvControls) },
            onGuide = { uiSounds?.open(); home.openOverlay(Overlay.Guide) },
            onNowPlaying = { uiSounds?.open(); home.openOverlay(Overlay.NowPlaying) },
            onNotifications = { uiSounds?.open(); home.openOverlay(Overlay.Notifications) },
            onOffline = { uiSounds?.open(); networkSettings?.let { runCatching { context.startActivity(it) } } },
            soundThrough = { soundThrough() },
            onSound = {
                uiSounds?.open()
                soundChoiceIntent(context, paired = true)?.let { runCatching { context.startActivity(it) } }
            },
            onSettings = { uiSounds?.open(); home.openOverlay(Overlay.QuickSettings) },
            // Above the rows, which reach over it with no Stage and would hide it from TalkBack.
            modifier = Modifier.zIndex(1f).graphicsLayer { alpha = roomAlpha.value },
            showClock = uiPrefs.showClock,
            kids = snapshot.kids,
            kidsEndsAt = state.kidsEndsAt,
        )
        Spacer(Modifier.height(34.dp))
        Box(Modifier.fillMaxSize()) {
            // The rows keep one layout whatever the Stage does: a layer translation moves them
            // and a clip hides what sits under the lowered Stage, so neither the proscenium
            // nor the band closing lays them out.
            val density = androidx.compose.ui.platform.LocalDensity.current
            val headerPx = with(density) { rowHeaderHeight().toPx() }
            val collapsedPx = with(density) { StageCollapsedHeight.toPx() }
            val belowStage = remember(collapsedPx) { TopInsetShape(collapsedPx) }
            if (uiPrefs.showStage) BandRise(state, firstRowId)
            val stageHidden = !uiPrefs.showStage
            CompositionLocalProvider(LocalBringIntoViewSpec provides pivotSpec(collapsedPx + headerPx), LocalPendingPresses provides state.pending, LocalTileMenus provides !snapshot.kids) {
                LazyColumn(
                    state = listState,
                    // Room for the lowered Stage above the first row, and enough below the last row for it to reach the focus line.
                    contentPadding = PaddingValues(top = StageCollapsedHeight, bottom = 760.dp + StageCollapsedHeight),
                    modifier = Modifier
                        .fillMaxWidth()
                        // Taller than its place by the band, so the rows still reach the foot of the screen once they have risen into it.
                        .tallerBy(collapsedPx.roundToInt())
                        .graphicsLayer {
                            // With no Stage the rows sit where they do once its lowered band has shut.
                            translationY = if (stageHidden) -collapsedPx else state.rowsOffset(this, collapsedPx)
                            shape = belowStage
                            clip = true
                        }
                        .onFocusChanged { if (it.hasFocus) state.focusCame(FocusRegion.Rows) }
                        .onPreviewKeyEvent { e ->
                            val focused = state.focusedRowId
                            when {
                                e.type != KeyEventType.KeyDown -> false
                                // Down from the last row stays there: the lowered Stage's strip
                                // sits below it in layout and must not be found.
                                e.key == Key.DirectionDown -> focused == snapshot.rows.lastOrNull()?.id
                                e.key != Key.DirectionUp -> false
                                // With no Stage, holding Up stops at the first row.
                                stageHidden -> e.isHeldUp() && focused == firstRowId
                                // Focus is on its way to the strip already.
                                state.region == FocusRegion.Stage -> true
                                // Asked for by name: while the band opens again the first row lies
                                // over it, and a search upward would find the top bar.
                                focused == firstRowId -> {
                                    toStage()
                                    true
                                }
                                else -> false
                            }
                        }
                        .focusGroup(),
                ) {
                items(snapshot.rows, key = { it.id }) { row ->
                    // A row kept off screen, or wholly under the lowered Stage, is told so, and its
                    // tiles then wait to be drawn until it shows.
                    val shown = remember(row.id) { derivedStateOf { listState.layoutInfo.visibleItemsInfo.any { it.key == row.id && it.offset + it.size > 0 } } }
                    ContentRow(
                        row = row,
                        isFocusedRow = { state.focusedRowId == row.id },
                        listState = state.rowListState(row.id),
                        requesterFor = { index -> state.rowRequester(row.id, index) },
                        onTileFocused = { tile, index, _ ->
                            when {
                                state.covered -> Unit
                                state.focusedRowId != row.id -> uiSounds?.tick(rowChange = true)
                                state.focusedTileIndex != index -> uiSounds?.tick()
                            }
                            state.tileFocused(row.id, index, tile.id)
                        },
                        enter = { state.enterRow(row, scope) },
                        onTileClick = { home.perform(it) },
                        onTileLongPress = { tile, bounds, fr -> home.openMenu(tile, row.id, bounds, fr) },
                        modifier = keptOnceMeasured(),
                        heldTileId = { heldHomeMenu()?.tile?.id },
                        heldRowId = { heldHomeMenu()?.rowId },
                        shown = { shown.value },
                        hint = { holdHint.takeIf { hintsOn.value && hintedRow.value == row.id } },
                    )
                }
            }
            }
            // Not a focus group: the box overlaps the rows, so as a group it would never count
            // as above a focused row. The band and the strip are the candidates instead.
            if (!stageHidden) Box(
                Modifier
                    .graphicsLayer { alpha = roomAlpha.value }
                    .onFocusChanged { if (it.hasFocus) state.focusCame(FocusRegion.Stage) }
                    .onPreviewKeyEvent { e ->
                        // Holding Up stops at the Stage: the way on to the top bar takes a press of its own.
                        if (e.isHeldUp()) return@onPreviewKeyEvent true
                        // Down from the strip enters the first row at the tile it was left on,
                        // instead of whichever tile happens to sit underneath.
                        val firstRow = snapshot.rows.firstOrNull()
                        if (e.key == Key.DirectionDown && e.type == KeyEventType.KeyDown && !state.playbillFocused && firstRow != null) {
                            scope.launch {
                                // The first row has to be composed to take focus.
                                if (listState.firstVisibleItemIndex > 0) listState.scrollToItem(0)
                                state.focusRow(firstRow)
                            }
                            true
                        } else {
                            false
                        }
                    },
            ) {
                StageSlot(
                    snapshot = snapshot,
                    state = state,
                    onPerform = { home.perform(it) },
                    onMenu = { tile, bounds, fr -> home.openMenu(tile, "stage", bounds, fr) },
                    onPrimary = { sp -> uiSounds?.open(); home.perform(sp.primary.action, sp.title) },
                    onSecondary = { sp -> uiSounds?.open(); sp.secondary?.let { s -> home.perform(s.action, sp.title) } },
                    onBandFocused = toStage,
                    onStart = { uiSounds?.open(); home.openOverlay(Overlay.Onboarding) },
                )
            }
        }
    }
}

/** The activity's start time, set by the app module. */
var startupReference: () -> Long = { 0L }

/**
 * Shuts the lowered Stage while focus is below the first row and opens it again on the way up,
 * over `proscenium` like the lowering it continues (DESIGN.md §5.2). It reads which row has focus
 * here, so a move between rows recomposes this and not the home.
 */
@Composable
private fun BandRise(state: HomeState, firstRowId: String?) {
    val away = state.region == FocusRegion.Rows && state.focusedRowId.let { it != null && it != firstRowId }
    val rise = animateFloatAsState(if (away) 1f else 0f, LoungeTheme.motion.proscenium(), label = "bandRise")
    SideEffect { state.bandRise = rise }
    // The focused tile moves on screen with the rows, and its light has to follow.
    val light = LocalLightState.current
    LaunchedEffect(rise) { snapshotFlow { rise.value }.collect { light.sourceMoved() } }
}

/** Measures the content [extra] px taller than its place and lets it run on below. */
private fun Modifier.tallerBy(extra: Int): Modifier = layout { measurable, constraints ->
    val height = constraints.maxHeight + extra
    val placeable = measurable.measure(constraints.copy(minHeight = height, maxHeight = height))
    layout(placeable.width, constraints.maxHeight) { placeable.place(0, 0) }
}

/** How long a live background that proved too heavy rests before it is tried again. */
private const val LIVE_RETRY_MS = 6 * 60 * 60 * 1000L

/**
 * What is behind the room: the live scene [backdrop] names when one is chosen and this TV can
 * draw it, and the still field otherwise and again when a scene proves too heavy. Shaded scenes
 * show while [live], and flat ones while [flat], which Lite mode leaves on since they cost little.
 */
@Composable
private fun HomeBackdrop(core: CoreClient, backdrop: String, live: Boolean, flat: Boolean, say: (String) -> Unit) {
    val context = LocalContext.current
    val light = LocalLightState.current
    // Read off the main thread; the still field shows until the scene is known.
    val chosenStyle by produceState<ShaderStyle?>(null, backdrop, live, flat) {
        value = if (backdrop == Prefs.STILL_BACKDROP) null else withContext(Dispatchers.IO) { ShaderStyles.find(context, core, backdrop) }?.takeIf { if (it.flat) flat else live }
    }
    val liveStyle = chosenStyle
    var liveFailed by remember(backdrop) { mutableStateOf(false) }
    // When a scene last proved too heavy, by the clock that runs through sleep, and whether that has been said.
    val heavyAt = remember(backdrop) { longArrayOf(0L) }
    val told = remember(backdrop) { booleanArrayOf(false) }
    // The home runs for weeks on a TV, so a scene that was too heavy once is tried again: when Lounge
    // next comes to the front, hours later. One that could not be drawn at all is not.
    LifecycleEventEffect(Lifecycle.Event.ON_START) {
        val rested = heavyAt[0] != 0L && android.os.SystemClock.elapsedRealtime() - heavyAt[0] >= LIVE_RETRY_MS
        if (liveFailed && rested) liveFailed = false
    }
    val onUnusable: (String) -> Unit = { why ->
        if (liveStyle != null) {
            android.util.Log.w("Lounge", "background: ${liveStyle.id} falls back to the still field: $why")
            val heavy = "too heavy" in why
            heavyAt[0] = if (heavy) android.os.SystemClock.elapsedRealtime() else 0L
            liveFailed = true
            // Said once, not at every later try. A compile error's own text is for the log, not the screen (DESIGN.md §8).
            if (!told[0]) say(context.getString(if (heavy) R.string.home_screen_background_too_heavy else R.string.home_screen_background_not_drawn, liveStyle.nameIn(context.resources)))
            told[0] = true
        }
    }
    when {
        liveStyle == null || liveFailed -> LightField(light)
        liveStyle.flat -> FlatBackdrop(liveStyle, light, onUnusable)
        android.os.Build.VERSION.SDK_INT >= 33 -> LiveBackdrop(liveStyle, light, onUnusable)
        else -> LightField(light)
    }
}

/**
 * Says once each time Lounge starts, while hints are owed, that holding OK does more: [hintedRow]
 * names the row to say it beside, once focus has rested on a tile there that has a menu.
 */
@Composable
private fun HoldHint(state: HomeState, uiPrefs: Prefs.UiPrefs, rows: List<tv.lounge.core.Row>, prefs: Prefs, hintedRow: androidx.compose.runtime.MutableState<String?>) {
    val homeOwner = LocalLifecycleOwner.current
    // Tiles have no menu in Kids mode, so nothing there says to hold OK.
    val hintsLeft = rememberUpdatedState(if (uiPrefs.holdHints && !state.kids) uiPrefs.holdHintsLeft else 0)
    val rowsNow = rememberUpdatedState(rows)
    LaunchedEffect(Unit) {
        var said = false
        snapshotFlow { Triple(state.region, state.focusedRowId, state.focusedTileIndex) }.collectLatest { (region, rowId, index) ->
            hintedRow.value = null
            if (said || region != FocusRegion.Rows || rowId == null) return@collectLatest
            delay(HOLD_HINT_REST_MS)
            // An app opened from the tile leaves focus where it was, with nobody looking at the row.
            if (!homeOwner.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) return@collectLatest
            val tile = rowsNow.value.firstOrNull { it.id == rowId }?.tiles?.getOrNull(index)
            if (hintsLeft.value <= 0 || state.overlay != Overlay.None || tile == null || !hasMenu(tile) || tile.id.startsWith("notice:")) return@collectLatest
            said = true
            hintedRow.value = rowId
            prefs.useHoldHint()
            delay(HOLD_HINT_SHOWN_MS)
            hintedRow.value = null
        }
    }
}

/** Opens what the person chose when the TV starts or wakes with Lounge in front and nothing open over it. */
@Composable
private fun StartsWith(uiPrefs: Prefs.UiPrefs, snapshot: HomeSnapshot, overlayOpen: () -> Boolean, perform: (action: String, title: String) -> Unit) {
    val context = LocalContext.current
    val homeOwner = LocalLifecycleOwner.current
    val prefsNow = rememberUpdatedState(uiPrefs)
    val snapshotNow = rememberUpdatedState(snapshot)
    val performNow = rememberUpdatedState(perform)
    LaunchedEffect(Unit) {
        var startedAt = 0L
        context.applicationContext.starts().collectLatest {
            // A TV just switched on is still reading its settings and its apps.
            withTimeoutOrNull(START_LOADS_MS) { snapshotFlow { prefsNow.value.loaded && snapshotNow.value.revision > 0uL }.first { it } } ?: return@collectLatest
            // Waking behind another app, the TV stays on that app, and a later press of Home opens only Lounge.
            withTimeoutOrNull(START_IN_FRONT_MS) { homeOwner.lifecycle.currentStateFlow.first { it.isAtLeast(Lifecycle.State.RESUMED) } } ?: return@collectLatest
            val ui = prefsNow.value
            val action = ui.startAction ?: return@collectLatest
            // One start is one opening, and something the TV no longer has is passed over without a word.
            val now = android.os.SystemClock.elapsedRealtime()
            if (!ui.onboardingDone || overlayOpen() || now - startedAt < START_ONCE_MS || !canStartWith(snapshotNow.value, action)) return@collectLatest
            startedAt = now
            performNow.value(action, ui.startTitle.orEmpty())
        }
    }
}

/** What Lounge has to say of the remote the next time it comes to the front. */
@Composable
private fun WordsOnComingForward(say: (String) -> Unit) {
    LowBatteryWord(say)
}

/**
 * Says once that a remote or controller is running low, the next time Lounge comes to the front.
 * One is said at a time, the lowest first, and only while Lounge is there to say it.
 */
@Composable
private fun LowBatteryWord(say: (String) -> Unit) {
    val context = LocalContext.current
    val homeOwner = LocalLifecycleOwner.current
    val scope = rememberCoroutineScope()
    val sayNow = rememberUpdatedState(say)
    val toldLow = remember { HashSet<String>() }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) {
        fun inFront() = homeOwner.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)
        scope.launch {
            // A remote reconnects on the press that brought Lounge forward, and reports a moment after.
            delay(ACCESSORY_SETTLE_MS)
            if (!inFront()) return@launch
            val lowest = withContext(Dispatchers.IO) { accessoryBatteries(context) }.firstOrNull { it.low && it.address !in toldLow } ?: return@launch
            if (!inFront()) return@launch
            toldLow += lowest.address
            sayNow.value(context.getString(R.string.home_screen_accessory_low, lowest.name, context.getString(R.string.updates_percent, lowest.percent)))
        }
    }
}

/** How long a TV just switched on may take to load before what it starts with is given up, and how long Lounge has to come to the front. */
private const val START_LOADS_MS = 20_000L
private const val START_IN_FRONT_MS = 2_000L

/** Starts closer together than this are one start: a TV switched on says so twice. */
private const val START_ONCE_MS = 10_000L

/** How long focus rests on a tile before the hint about holding OK, and how long the hint stays. */
private const val HOLD_HINT_REST_MS = 2_500L
private const val HOLD_HINT_SHOWN_MS = 8_000L

/** How long after coming forward the accessories' batteries are read. */
private const val ACCESSORY_SETTLE_MS = 6_000L

/** Everything below [top]: the part of the rows' layer the lowered Stage does not cover. */
private data class TopInsetShape(val top: Float) : androidx.compose.ui.graphics.Shape {
    override fun createOutline(size: androidx.compose.ui.geometry.Size, layoutDirection: androidx.compose.ui.unit.LayoutDirection, density: androidx.compose.ui.unit.Density) =
        androidx.compose.ui.graphics.Outline.Rectangle(androidx.compose.ui.geometry.Rect(0f, top, size.width, size.height))
}

internal fun Overlay.isSheet(): Boolean = when (this) {
    Overlay.QuickSettings, is Overlay.SettingsPage, Overlay.StartWith, Overlay.Ambient, Overlay.Lite, Overlay.Sounds, Overlay.PowerSetup, Overlay.TvControls, Overlay.Channels, Overlay.Rows,
    Overlay.Plugins, is Overlay.PluginDetail, is Overlay.PluginSheet, Overlay.HomeRole, Overlay.Language, Overlay.Companion, Overlay.Updates,
    Overlay.Notifications, is Overlay.NotificationDetail, Overlay.NotificationSettings, Overlay.AskAi, is Overlay.WhatsNew, Overlay.Kids, is Overlay.KidsApps, Overlay.Remove,
    is Overlay.AppGroups, is Overlay.AppName, is Overlay.GroupEdit, Overlay.RemoteButtons, is Overlay.RemoteButtonJob, Overlay.OwnThemes, is Overlay.OwnTheme,
    -> true
    else -> false
}

/**
 * A failure to open [title] as a sentence with its cause and its fix (DESIGN.md §7.4, §10). The
 * raw reason goes to the log only; one not known here gets a plain sentence, never its own text.
 */
internal fun friendlyError(resources: Resources, e: Throwable, title: String): String {
    val m = e.reason
    android.util.Log.w("Lounge", "couldn't open $title: $m")
    return friendlyReason(resources, e, m, title)
}

/** The sentence for [reason], the failure's own words, kept apart from the log so it can be tested. */
internal fun friendlyReason(resources: Resources, e: Throwable, reason: String, title: String): String {
    val m = reason.lowercase()
    // A plugin's own sentence, and the host's for one that stopped, show as written.
    if (e is tv.lounge.core.CoreException.Plugin && readsAsSentence(reason)) return reason.trim()
    // The platform says these in the language in use, so they are known by its own words for them.
    fun says(@androidx.annotation.StringRes platform: Int) = resources.getString(platform).lowercase() in m
    val sentence = when {
        e is tv.lounge.core.CoreException.DiskFull || says(PlatformR.string.android_platform_settings_not_saved) -> R.string.home_screen_error_storage_full
        e is tv.lounge.core.CoreException.UnknownAction -> R.string.home_screen_error_gone
        "no activity found" in m || "activitynotfound" in m || "no launch intent" in m || "nothing can open" in m ->
            R.string.home_screen_error_nothing_opens
        "not installed" in m -> R.string.home_screen_error_not_installed
        says(PlatformR.string.android_platform_no_video_player) || "no video player" in m -> R.string.home_screen_error_no_video_player
        says(PlatformR.string.android_platform_no_player) || "no player" in m -> R.string.home_screen_error_no_player
        says(PlatformR.string.android_platform_needs_notification_access) || "notification access" in m -> R.string.home_screen_error_notification_access
        says(PlatformR.string.android_platform_not_playing) || "not playing" in m -> R.string.home_screen_error_not_playing
        "did not answer" in m || "didn't answer" in m -> R.string.home_screen_error_no_answer
        "busy" in m -> R.string.home_screen_error_busy
        says(PlatformR.string.android_platform_link_refused) || says(PlatformR.string.android_platform_link_unknown) || "won't open that link" in m || "not one lounge can open" in m -> R.string.home_screen_error_wrong_link
        "permission" in m || "not allowed" in m || "security" in m -> R.string.home_screen_error_not_allowed
        e is tv.lounge.core.CoreException.Plugin -> R.string.home_screen_error_plugin_stopped
        else -> R.string.home_screen_error_other
    }
    // The words that stand in for a channel's name are no name, so they go without its quotes.
    val unnamed = resources.getString(R.string.home_screen_that_channel)
    return resources.getString(sentence, title).let { if (title == unnamed) unquoted(it, unnamed) else it }
}

/**
 * Whether [text] is already a sentence for the screen: a capital first, a full stop or question mark last.
 * A mark that opens a question, an exclamation or a quotation may come before the capital. A
 * full-width mark ends only written text, and Chinese has no capitals.
 */
internal fun readsAsSentence(text: String): Boolean {
    val t = text.trim()
    if (t.isEmpty() || t.length > 400) return false
    return t.last() in "。？！" || t.trimStart('¿', '¡', '«', '„', '“', '"', '‹', ' ', '\u00A0').firstOrNull()?.isUpperCase() == true && (t.endsWith('.') || t.endsWith('?'))
}

internal fun hasTvListings(context: android.content.Context): Boolean =
    androidx.core.content.ContextCompat.checkSelfPermission(context, "android.permission.READ_TV_LISTINGS") ==
        android.content.pm.PackageManager.PERMISSION_GRANTED

internal fun hasNotificationAccess(context: android.content.Context): Boolean =
    androidx.core.app.NotificationManagerCompat.getEnabledListenerPackages(context).contains(context.packageName)

internal fun isDefaultHome(context: android.content.Context): Boolean {
    val intent = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME)
    val resolved = context.packageManager.resolveActivity(intent, android.content.pm.PackageManager.MATCH_DEFAULT_ONLY)
    return resolved?.activityInfo?.packageName == context.packageName
}

/**
 * The Stage's slot: the only place that reads the selection and expansion, so moving along the
 * strip recomposes this small function and not the whole home screen.
 */
@Composable
private fun StageSlot(
    snapshot: HomeSnapshot,
    state: HomeState,
    onPerform: (Tile) -> Unit,
    onMenu: (Tile, Rect, FocusRequester) -> Unit,
    onPrimary: (StageSpotlight) -> Unit,
    onSecondary: (StageSpotlight) -> Unit,
    onBandFocused: () -> Unit,
    onStart: () -> Unit,
) {
    val uiSounds = LoungeTheme.sounds
    val motion = LoungeTheme.motion
    val expanded = state.stageExpanded
    val height = animateDpAsState(if (expanded) StageExpandedHeight else StageCollapsedHeight, motion.proscenium(), label = "stageHeight")
    SideEffect { state.stageHeight = height }
    val closing: () -> Float = remember(state) { { state.bandRise?.value ?: 0f } }
    val light = LocalLightState.current
    LaunchedEffect(height) { snapshotFlow { height.value }.collect { light.sourceMoved() } }
    // Once the viewer has moved along the strip, the selection follows its tile's id, so a snapshot
    // that reorders the strip keeps the playbill on the focused tile; the last index stands in once
    // the tile is gone. Before that it is the first tile.
    val strip = rememberUpdatedState(snapshot.stage.strip)
    val selected = remember {
        derivedStateOf {
            val tiles = strip.value
            val id = state.stageTileId
            val byId = if (id == null) -1 else tiles.indexOfFirst { it.id == id }
            when {
                !state.stageChosen -> 0
                byId >= 0 -> byId
                else -> state.stageIndex.coerceIn(0, (tiles.size - 1).coerceAtLeast(0))
            }
        }
    }
    SideEffect { state.stageIndex = selected.value }
    StageView(
        stage = snapshot.stage,
        selectedIndex = selected.value,
        selected = remember(selected) { object : androidx.compose.runtime.IntState { override val intValue: Int get() = selected.value } },
        expanded = expanded,
        height = height,
        closing = closing,
        indexed = snapshot.revision > 0uL,
        kids = snapshot.kids,
        stripRequester = state::stripRequester,
        stripFocus = { state.stripFocus() },
        playbillFocus = state.playbillFocus,
        upFocus = state.topBarFocus,
        onPlaybillFocusChanged = { state.playbillFocused = it },
        onStripFocused = { index, tile ->
            if (!state.covered && (state.stageTileId != tile.id || state.focusedRowId != null)) uiSounds?.tick()
            state.stripFocused(index, tile.id)
        },
        onStripClick = onPerform,
        onStripLongPress = onMenu,
        onStripMoved = { state.stageChosen = true },
        onPrimary = onPrimary,
        onSecondary = onSecondary,
        onBandFocused = onBandFocused,
        onStart = onStart,
    )
}

/** Runs [then] each time [shown] turns false. Kept out of [HomeScreen], which is near the dex register limit. */
@Composable
private fun WhenTurnedOff(shown: Boolean, then: suspend () -> Unit) {
    LaunchedEffect(shown) { if (!shown) then() }
}
