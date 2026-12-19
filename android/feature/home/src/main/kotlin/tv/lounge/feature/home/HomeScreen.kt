package tv.lounge.feature.home

import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeoutOrNull
import android.content.Intent
import android.content.res.Resources
import androidx.annotation.StringRes
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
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
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.graphics.Color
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
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.onSubscription
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import tv.lounge.core.CoreClient
import tv.lounge.core.HomeSnapshot
import tv.lounge.core.LayoutCommand
import tv.lounge.core.StageSpotlight
import tv.lounge.core.Tile
import tv.lounge.core.reason
import tv.lounge.platform.R as PlatformR
import tv.lounge.design.FieldSleep
import tv.lounge.design.LightField
import tv.lounge.design.LocalLightState
import tv.lounge.design.LoungeTheme
import tv.lounge.design.LoungeToastHost
import tv.lounge.design.Presence
import tv.lounge.design.RoomLights
import tv.lounge.design.ToastController
import tv.lounge.design.sounds
import tv.lounge.platform.AndroidPlatform
import tv.lounge.platform.NoNotifications
import tv.lounge.platform.NotificationSource
import tv.lounge.platform.Prefs
import tv.lounge.platform.RemoteButton
import tv.lounge.platform.RemoteButtons
import tv.lounge.platform.UiCommand
import kotlin.math.roundToInt

private const val IDLE_AFTER_MS = 20_000L

/** How long after a control is pressed in search its plugin is asked again, once the press has had time to show. */
private const val SEARCH_AGAIN_AFTER_MS = 900L
/** Home within this long of the last Home press keeps the strip's selection; later it starts over. */
private const val HOME_KEEPS_PLACE_MS = 10 * 60_000L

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
    LaunchedEffect(uiPrefs.sounds, uiSounds) { uiSounds?.enabled = uiPrefs.sounds }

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
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { state.touched() }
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
    val allAppsOpen = overlay == Overlay.AllApps || menu?.under == Overlay.AllApps
    val homeMenu = menu?.takeIf { it.under == Overlay.None }
    val saverShown = overlay == Overlay.Ambient || overlay == Overlay.AmbientPreview
    val opaqueOverlay = searchOpen || allAppsOpen || overlay == Overlay.Onboarding || saverShown
    FieldSleep(light, { state.lastInputAt }, opaqueOverlay)
    // Rows off screen are built in idle time and every row is kept once built, so neither the
    // proscenium nor a move between rows composes a row in the middle of a frame.
    val rowIdsNow = rememberUpdatedState(remember(snapshot.rows) { snapshot.rows.map { it.id } })
    val rowsAhead = remember { EveryRowPrefetch { rowIdsNow.value } }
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

    // The updater's notice tile and the one-time word after an update.
    LaunchedEffect(updates) {
        val updated = updates.takeJustUpdatedFrom()?.let { context.getString(R.string.home_screen_updated, updates.currentVersion) }
        // Notification access given before it covered notifications does not turn them on: the person is told where to.
        val offered = NotificationWords.OFFERED.takeIf { prefs.settleNotifications(hasNotificationAccess(context)) }?.let { context.getString(it) }
        if (updated != null && offered != null) say(R.string.home_screen_two_notes, updated, offered) else (updated ?: offered)?.let { say(it) }
        updates.state.collect { s ->
            val waiting = s is tv.lounge.update.UpdateState.NeedsConfirmation ||
                (s is tv.lounge.update.UpdateState.Ready && s.path == tv.lounge.update.InstallPath.NeedsPermission)
            core.setUpdateNotice(if (waiting) s.release?.version?.toString() else null)
        }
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
                    state.rowListState(first.id).scrollToItem(0)
                    state.focusedTileIndex = 0
                    state.focusRow(first.id)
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

    /** Whether [button] is a top-bar chip that has left with what it showed, or a button turned off. */
    fun chipGone(button: FocusRequester?): Boolean =
        (button === state.topBar.tvControls && !tvControlsShown.value) ||
            (button === state.topBar.nowPlaying && snapshot.nowPlaying == null) ||
            (button === state.topBar.notifications && notices.value.list.isEmpty()) ||
            (button === state.topBar.offline && !offline()) ||
            (button === state.topBar.sound && soundThrough() == null)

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
                    rows.isNotEmpty() -> state.focusRow(rows.first().id)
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
        val back = state.opener?.takeUnless { chipGone(it) }
        clearOverlays()
        scope.launch { if (back == null || !back.requestWhenReady(6)) focusHome() }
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
        // Listening asked for before the home was here to hear of it is taken up now.
        platform.commands.onSubscription { if (platform.listenWaits) emit(UiCommand.Listen) }.collect { cmd ->
            when (cmd) {
                is UiCommand.Toast -> say(cmd.message)
                UiCommand.InstallUpdate -> Unit
                UiCommand.OpenTvControls -> openOverlay(Overlay.TvControls)
                // From the phone: only while Lounge is in front with nothing open, or the screen would wait behind another app.
                UiCommand.OpenAllApps -> if (state.overlay == Overlay.None && lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) { uiSounds?.open(); openOverlay(Overlay.AllApps) }
                UiCommand.OpenAccess -> if (state.overlay == Overlay.None && lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) { uiSounds?.open(); openOverlay(Overlay.SettingsPage(SettingsSection.Access)) }
                is UiCommand.OpenPlugin -> if (state.overlay == Overlay.None && lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) { uiSounds?.open(); openOverlay(Overlay.PluginDetail(cmd.id)) }
                // A plugin's own screens open over the home, or over the sheet a press was made in.
                is UiCommand.OpenPluginSheet -> if (state.overlay != Overlay.Onboarding && lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) {
                    uiSounds?.open()
                    val next = Overlay.PluginSheet(cmd.plugin, cmd.id)
                    if (state.overlay.isSheet()) openSheet(next) else openOverlay(next)
                }
                is UiCommand.OpenLive -> if (state.overlay != Overlay.Onboarding && lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) {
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
                UiCommand.Listen -> if (platform.takeListen()) scope.launch {
                    withTimeoutOrNull(4_000) { lifecycle.currentStateFlow.first { it.isAtLeast(Lifecycle.State.RESUMED) } } ?: return@launch
                    if (state.overlay == Overlay.Onboarding || state.overlay is Overlay.Voice) return@launch
                    // Read afresh: just after a start the home may not have heard yet that Ask AI is on.
                    state.readAsk(core)
                    clearOverlays()
                    // A TV that cannot listen still takes a typed question, in Search.
                    speak?.invoke(state.topBar.voice) ?: openOverlay(Overlay.Search)
                }
                // A question from the phone is answered on the TV, as one typed in Search is.
                is UiCommand.Ask -> scope.launch {
                    state.readAsk(core)
                    if (state.askReady && state.overlay != Overlay.Onboarding) {
                        clearOverlays()
                        state.overlay = Overlay.Voice(Overlay.None, state.topBar.voice, ask = true, heard = cmd.question, typed = true)
                    }
                }
                is UiCommand.Search -> {
                    state.pendingSearch = cmd.query
                    if (state.overlay != Overlay.Search) openOverlay(Overlay.Search)
                }
                // Home from another app: the rows are already home when the window appears. After
                // a while away the Stage opens on its first tile again (DESIGN.md 6.4).
                UiCommand.GoHome -> {
                    state.touched()
                    val now = System.currentTimeMillis()
                    if (now - state.lastHomeAt > HOME_KEEPS_PLACE_MS) {
                        state.stageTileId = null
                        state.stageIndex = 0
                        state.stageChosen = false
                    }
                    state.lastHomeAt = now
                    // Setup steps not yet finished stay up at the step reached.
                    if (state.overlay != Overlay.Onboarding || onboardingDone.value) {
                        clearOverlays()
                        goToStage(snap = true)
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
                state.focusRow(next.rowId)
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
        if (state.overlay != Overlay.None) return@LaunchedEffect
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
                        runCatching { state.stripFocus().requestFocus() }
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
                    uiSounds?.repeating = e.nativeKeyEvent.repeatCount > 0
                } else if (e.type == KeyEventType.KeyUp) {
                    uiSounds?.repeating = false
                }
                when {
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
        HomeBackdrop(core, uiPrefs.backdrop, liveBackdrops) { say(it) }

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
    // An empty home has no strip; its Start button takes focus instead.
    val emptyHome = uiPrefs.showStage && snapshot.revision > 0uL && snapshot.stage.spotlights.isEmpty()
    LaunchedEffect(emptyHome) {
        if (emptyHome && state.region == FocusRegion.Stage && state.overlay == Overlay.None) state.playbillFocus.requestWhenReady()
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
private class HomeActions(private val toasts: ToastController, private val context: android.content.Context) {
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

    fun clearOverlays() = onClearOverlays()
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
    val holdHint = stringResource(R.string.rows_hold_hint)
    val hintsOn = rememberUpdatedState(uiPrefs.holdHints)
    // The rows read the open menu through this, so opening one recomposes only the tile it came from.
    val heldHomeMenu: () -> Overlay.TileMenu? = { (state.overlay as? Overlay.TileMenu)?.takeIf { it.under == Overlay.None } }
    Column(Modifier.fillMaxSize()) {
        TopBar(
            showTvControls = tvControlsShown.value,
            showGuide = !snapshot.kids && (snapshot.rows + snapshot.hiddenRows).any { it.id == "live" },
            nowPlaying = nowPlaying,
            notifications = notices,
            offline = { offline() },
            focus = state.topBar,
            // Down lands on the Stage's strip, or with no Stage on the first row, where it last was.
            downFocus = {
                val first = snapshot.rows.firstOrNull()
                when {
                    uiPrefs.showStage -> state.stripFocus()
                    first == null -> FocusRequester.Default
                    else -> state.rowRequester(first.id, if (state.focusedRowId == first.id) state.focusedTileIndex.coerceIn(0, (first.tiles.size - 1).coerceAtLeast(0)) else 0)
                }
            },
            onFocused = { state.region = FocusRegion.TopBar; light.clear() },
            onSearch = { uiSounds?.open(); home.openOverlay(Overlay.Search) },
            onVoice = speak?.let { listen -> { listen(state.topBar.voice) } },
            askAi = state.askReady,
            onTvControls = { uiSounds?.open(); home.openOverlay(Overlay.TvControls) },
            onGuide = { uiSounds?.open(); home.openOverlay(Overlay.Guide) },
            onNowPlaying = { uiSounds?.open(); home.openOverlay(Overlay.NowPlaying) },
            onNotifications = { uiSounds?.open(); home.openOverlay(Overlay.Notifications) },
            onOffline = { uiSounds?.open(); networkSettings?.let { runCatching { context.startActivity(it) } } },
            soundThrough = { soundThrough() },
            // To the TV's list of what is paired, or its sound screen, or its settings, whichever it has.
            onSound = {
                uiSounds?.open()
                (pairedAccessoriesIntent(context) ?: soundSettingsIntent(context) ?: tvSettingsIntent(context))?.let { runCatching { context.startActivity(it) } }
            },
            onSettings = { uiSounds?.open(); home.openOverlay(Overlay.QuickSettings) },
            modifier = Modifier.graphicsLayer { alpha = roomAlpha.value },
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
            CompositionLocalProvider(LocalBringIntoViewSpec provides pivotSpec(collapsedPx + headerPx), LocalPendingPresses provides state.pending) {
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
                        .onFocusChanged { if (it.hasFocus) state.region = FocusRegion.Rows }
                        .onPreviewKeyEvent { e ->
                            // Down from the last row stays there: the lowered Stage's strip
                            // sits below it in layout and must not be found.
                            e.key == Key.DirectionDown && e.type == KeyEventType.KeyDown && state.focusedRowId == snapshot.rows.lastOrNull()?.id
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
                            if (state.focusedRowId != row.id) uiSounds?.tick(rowChange = true) else if (state.focusedTileIndex != index) uiSounds?.tick()
                            state.focusedRowId = row.id
                            state.focusedTileIndex = index
                            state.focusedTileId = tile.id
                        },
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
                    .onFocusChanged { if (it.hasFocus) state.region = FocusRegion.Stage }
                    .onPreviewKeyEvent { e ->
                        // Down from the strip enters the first row at its leftmost tile, like the
                        // system launcher, instead of whichever tile happens to sit underneath.
                        val firstRow = snapshot.rows.firstOrNull()
                        if (e.key == Key.DirectionDown && e.type == KeyEventType.KeyDown && !state.playbillFocused && firstRow != null) {
                            scope.launch {
                                // The first row has to be composed to take focus.
                                if (listState.firstVisibleItemIndex > 0) listState.scrollToItem(0)
                                state.focusRow(firstRow.id)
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
                    onBandFocused = { uiSounds?.tick(); home.goToStage() },
                    onStart = { uiSounds?.open(); home.openOverlay(Overlay.Onboarding) },
                )
            }
        }
    }
}

/**
 * Everything that opens over the home: the screensaver's preview, the sheets, the full pages,
 * Search, All apps, the listening panel, a tile's menu and the setup steps. Each stays composed
 * through its exit so it can animate out.
 */
@Composable
private fun HomeOverlays(
    home: HomeActions,
    state: HomeState,
    snapshots: State<HomeSnapshot>,
    uiPrefs: Prefs.UiPrefs,
    core: CoreClient,
    platform: AndroidPlatform,
    prefs: Prefs,
    power: tv.lounge.power.PowerSetup,
    updates: tv.lounge.update.UpdateManager,
    notifications: NotificationSource,
    notices: StateFlow<NotificationsShown>,
    phoneText: PhoneText,
    speak: ((FocusRequester) -> Unit)?,
    tvListens: (() -> Unit)?,
    listensHere: Boolean,
    /** How many times search has been told to ask the plugins again, read where it is used. */
    searchAgain: () -> Int,
    sound: State<SoundOutput?>,
    onSetupDone: () -> Unit,
) {
    val snapshot by snapshots
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val motion = LoungeTheme.motion
    val uiSounds = LoungeTheme.sounds
    val powerStatus by power.status.collectAsStateWithLifecycle()
    var isDefaultHome by remember { mutableStateOf(isDefaultHome(context)) }
    val nowPlaying = snapshot.nowPlaying
    val overlay = state.overlay
    val menu = overlay as? Overlay.TileMenu
    val voice = overlay as? Overlay.Voice
    // A menu opened from a search result keeps Search open beneath it, and so does the listening panel.
    val searchOpen = overlay == Overlay.Search || menu?.under == Overlay.Search || voice?.under == Overlay.Search
    val allAppsOpen = overlay == Overlay.AllApps || menu?.under == Overlay.AllApps
    val saverShown = overlay == Overlay.Ambient || overlay == Overlay.AmbientPreview
    // Search and All apps read the open menu through this, so opening one recomposes only its tile.
    val heldMenu: () -> Overlay.TileMenu? = { state.overlay as? Overlay.TileMenu }

    /** Where [tileId] sits in the home row [rowId] right now, or -1. */
    fun indexInRow(rowId: String, tileId: String): Int =
        snapshot.rows.firstOrNull { it.id == rowId }?.tiles?.indexOfFirst { it.id == tileId } ?: -1

    // The screensaver as it will be: behind its sheet while a style is chosen, and alone for
    // the full look, which any key ends.
    Presence(if (saverShown) Unit else null) { _, visibleState ->
        AnimatedVisibility(visibleState, enter = fadeIn(motion.curtain()), exit = fadeOut(motion.settle())) {
            Box(Modifier.fillMaxSize()) {
                Screensaver(core = core, prefs = prefs, preview = true)
                // A scene's surface is behind the window and cannot fade, so black covers it as it leaves.
                if (!visibleState.targetState) Box(Modifier.fillMaxSize().background(Color.Black))
                if (state.overlay == Overlay.AmbientPreview) {
                    AmbientPreviewKeys(onClose = {
                        home.close()
                        state.sheetLeft = Overlay.AmbientPreview
                        state.overlay = Overlay.Ambient
                    })
                }
            }
        }
    }

    // Overlays stay composed through their exit so each can animate out.
    Presence(overlay.takeIf { it.isSheet() }) { ov, visibleState ->
        RightSheet(
            visibleState = visibleState,
            key = ov,
            // A plugin's sheets open one from another, each a step deeper.
            depth = ov.sheetDepth() + if (ov is Overlay.PluginSheet) state.sheetTrail.size else 0,
            // The screensaver behind its own sheet is shown as it will look, not dimmed.
            scrim = ov != Overlay.Ambient,
            onDismiss = {
                val previous = state.sheetTrail.removeLastOrNull()
                if (previous != null) {
                    home.close()
                    state.sheetLeft = ov
                    state.overlay = previous
                } else {
                    home.closeOverlay()
                }
            },
        ) { first, shown ->
            CompositionLocalProvider(LocalPhoneText provides phoneText) {
                SheetContent(
                    overlay = shown,
                    first = first,
                    cameFrom = state.sheetLeft,
                    core = core,
                    platform = platform,
                    prefs = prefs,
                    uiPrefs = uiPrefs,
                    power = power,
                    updates = updates,
                    powerStatus = powerStatus,
                    theme = uiPrefs.theme,
                    sounds = uiPrefs.sounds,
                    lite = uiPrefs.liteMode,
                    reduced = uiPrefs.reducedMotion,
                    showMobile = uiPrefs.showMobileApps,
                    isDefaultHome = isDefaultHome,
                    onHomeChanged = { isDefaultHome = isDefaultHome(context) },
                    say = home::say,
                    open = { next ->
                        uiSounds?.open()
                        if (next == Overlay.Onboarding) state.setupFromSettings = true
                        // Back from one of the two full pages returns to the sheet that opened it.
                        if (next == Overlay.About || next == Overlay.Donate) {
                            state.sheetTrail += state.overlay
                            state.sheetLeft = null
                        }
                        home.openSheet(next)
                    },
                    forget = { gone -> state.sheetTrail.removeAll { it == gone } },
                    back = { from -> if (state.overlay == from) home.backFrom(from) },
                    soundOutput = { sound.value },
                    notices = notices,
                    notifications = notifications,
                    notificationIndex = { state.notificationIndex },
                    onNotificationIndex = { state.notificationIndex = it },
                    pluginSheetRow = { state.pluginSheetRows[it] },
                    onPluginSheetRow = { sheet, row -> state.pluginSheetRows[sheet] = row },
                )
            }
        }
    }

    Presence(overlay as? Overlay.Live) { ov, visibleState ->
        LivePictureScreen(
            core = core,
            plugin = ov.plugin,
            title = ov.title,
            url = ov.url,
            visibleState = visibleState,
            onClose = {
                val previous = state.sheetTrail.removeLastOrNull()
                if (previous != null) {
                    home.close()
                    state.sheetLeft = ov
                    state.overlay = previous
                } else {
                    home.closeOverlay()
                }
            },
        )
    }

    Presence(if (overlay == Overlay.Guide) Unit else null) { _, visibleState ->
        GuideSheet(
            loadGuide = { from -> core.guide(from, 3u) },
            visibleState = visibleState,
            onTune = { action -> uiSounds?.open(); home.perform(action, context.getString(R.string.home_screen_that_channel)) },
            onDismiss = { home.closeOverlay() },
        )
    }

    Presence(nowPlaying.takeIf { overlay == Overlay.NowPlaying }) { np, visibleState ->
        NowPlayingCard(
            np = np,
            visibleState = visibleState,
            onCommand = { cmd -> home.perform("media:${np.`package`}:$cmd", np.title) },
            onOpenApp = { uiSounds?.open(); runCatching { platform.launchApp(np.`package`, "") }.onFailure { home.say(friendlyError(context.resources, it, np.appLabel)) } },
            onDismiss = { home.closeOverlay() },
        )
    }

    Presence(if (searchOpen) Unit else null) { _, visibleState ->
        CompositionLocalProvider(LocalPhoneText provides phoneText, LocalPendingPresses provides state.pending) {
            SearchScreen(
                snapshot = snapshot,
                visibleState = visibleState,
                pendingQuery = state.pendingSearch,
                pendingSpoken = state.pendingSpoken,
                onQueryTaken = { state.pendingSearch = null; state.pendingSpoken = false },
                onVoice = speak,
                // A typed question goes to Ask AI over the search it was typed in.
                onAsk = if (state.askReady) { asked, from -> state.overlay = Overlay.Voice(Overlay.Search, from, ask = true, heard = asked, typed = true) } else null,
                covered = menu != null || voice != null,
                heldTileId = { heldMenu()?.tile?.id },
                heldRowId = { heldMenu()?.rowId },
                onTileFocused = { _, _ -> },
                onTileClick = { home.perform(it) },
                onTileLongPress = { tile, rowId, bounds, fr -> home.openMenu(tile, rowId, bounds, fr) },
                onClose = { home.closeOverlay() },
                searchPlugins = { q -> core.searchPlugins(q) },
                again = searchAgain(),
            )
        }
    }

    Presence(if (allAppsOpen) Unit else null) { _, visibleState ->
        CompositionLocalProvider(LocalPhoneText provides phoneText) {
            AllAppsScreen(
                apps = snapshot.allApps,
                sort = uiPrefs.allAppsSort,
                onSetSort = { s -> scope.launch { prefs.setAllAppsSort(s) } },
                visibleState = visibleState,
                covered = menu != null,
                heldTileId = { heldMenu()?.tile?.id },
                onTileClick = { home.perform(it) },
                onTileLongPress = { tile, bounds, fr -> home.openMenu(tile, "allapps", bounds, fr) },
                onClose = { home.closeOverlay() },
            )
        }
    }

    // The listening panel draws over the home, or over Search when it opened from there.
    Presence(voice) { ov, visibleState ->
        if (ov.ask) {
            AskHost(
                ask = ov,
                visibleState = visibleState,
                core = core,
                uiPrefs = uiPrefs,
                prefs = prefs,
                power = power,
                listensHere = listensHere,
                alone = state.askAlone,
                onKey = { key -> platform.sendKey(key) },
                onTvScreen = tvListens?.let { listen ->
                    {
                        if (state.overlay == ov) {
                            state.overlay = ov.under
                            state.askHearsNext = true
                            scope.launch { ov.returnFocus.requestWhenReady() }
                            listen()
                        }
                    }
                },
                onDone = { tiles, words ->
                    if (state.overlay == ov) {
                        if (ov.under == Overlay.None) state.opener = ov.returnFocus
                        home.closeOverlay(sound = tiles.isEmpty())
                        tiles.forEach { home.perform(it) }
                        words?.let { home.say(it) }
                    }
                },
                onSearch = { words ->
                    if (state.overlay == ov) {
                        state.pendingSearch = words
                        state.pendingSpoken = !ov.typed
                        if (ov.under == Overlay.None) state.opener = ov.returnFocus
                        state.overlay = Overlay.Search
                    }
                },
                onDismiss = {
                    if (state.overlay == ov) {
                        home.close()
                        state.overlay = ov.under
                        scope.launch { if (!ov.returnFocus.requestWhenReady(6) && ov.under == Overlay.None) home.focusHome() }
                    }
                },
            )
        } else VoicePanel(
            language = uiPrefs.language,
            visibleState = visibleState,
            onHeard = { words ->
                state.pendingSearch = words
                state.pendingSpoken = true
                if (ov.under == Overlay.None) {
                    state.opener = ov.returnFocus
                    state.sheetTrail.clear()
                    state.sheetLeft = null
                }
                state.overlay = Overlay.Search
            },
            // Focus goes back to what opened the panel first, so it is there when the TV's screen closes.
            onTvScreen = tvListens?.let { listen ->
                {
                    if (state.overlay == ov) {
                        state.overlay = ov.under
                        state.askHearsNext = false
                        scope.launch { ov.returnFocus.requestWhenReady() }
                        listen()
                    }
                }
            },
            onDismiss = {
                if (state.overlay == ov) {
                    home.close()
                    state.overlay = ov.under
                    scope.launch { if (!ov.returnFocus.requestWhenReady(6) && ov.under == Overlay.None) home.focusHome() }
                }
            },
        )
    }

    // The menu draws over Search or All apps when it opened from one of their tiles.
    Presence(menu) { ov, visibleState ->
        val pkg = ov.tile.id.removePrefix("app:")
        // Search keeps the home's row ids; hiding a row from there would be a surprise.
        val homeRow = if (ov.under == Overlay.Search) null else snapshot.rows.firstOrNull { it.id == ov.rowId }
        // The group whose row the tile sits in, where it sits in one.
        val group = homeRow?.let { groupOfRow(it.id) }
        fun moveTo(index: Int) = if (group != null) LayoutCommand.MoveInGroup(group, pkg, index.toUInt()) else LayoutCommand.MoveApp(pkg, index.toUInt())
        // The tile takes focus back before a sheet opens, so closing the sheet returns to it.
        // Over All apps, Back from the sheet returns there.
        fun fromMenu(sheet: Overlay) {
            uiSounds?.open()
            state.overlay = ov.under
            scope.launch {
                ov.returnFocus.requestWhenReady(6)
                if (ov.under == Overlay.AllApps) {
                    home.openOverlay(sheet)
                    state.sheetTrail += ov.under
                } else {
                    home.openOverlay(sheet, from = ov.returnFocus)
                }
            }
        }
        val extras = rememberAppMenuExtras(ov.tile, power, snapshot.kids)
        TileMenuPopover(
            tile = ov.tile,
            anchor = ov.anchor,
            items = menuItemsFor(
                tile = ov.tile,
                rowId = ov.rowId,
                rowTitle = homeRow?.title,
                isPinned = ov.tile.pinned,
                // Moves stay among the pins: hopping past a recent app would pin it unasked.
                canMoveLeft = indexInRow(ov.rowId, ov.tile.id) > 0,
                // In a group every app can be moved past.
                canMoveRight = indexInRow(ov.rowId, ov.tile.id).let { at ->
                    at >= 0 && homeRow?.tiles?.getOrNull(at + 1)?.let { next -> next.pinned || group != null } == true
                },
                groupName = homeRow?.title.takeIf { group != null },
                onGroups = { fromMenu(Overlay.AppGroups(ov.tile)) },
                onRename = { fromMenu(Overlay.AppName(ov.tile)) },
                onRemoveFromGroup = {
                    group?.let { core.command(LayoutCommand.RemoveFromGroup(it, pkg)) }
                    home.say(R.string.home_screen_removed_from_group, homeRow?.title.orEmpty())
                },
                onEditGroup = { group?.let { fromMenu(Overlay.GroupEdit(it)) } },
                onMarkWatched = { core.command(LayoutCommand.MarkWatched(ov.tile.id)); home.say(R.string.home_screen_marked_watched) },
                isStagePinned = ov.tile.stagePinned,
                stageShown = uiPrefs.showStage,
                onHide = { core.command(LayoutCommand.HideItem(ov.tile.id)); home.say(R.string.home_screen_hidden) },
                onShow = { core.command(LayoutCommand.UnhideItem(ov.tile.id)); home.say(R.string.home_screen_shown) },
                onHideAllFrom = {
                    ov.tile.provider?.let { core.command(LayoutCommand.MuteProvider(it)) }
                    home.say(R.string.home_screen_source_hidden, ov.tile.providerName.orEmpty())
                },
                onHideRow = {
                    core.command(LayoutCommand.HideRow(ov.rowId))
                    val hidden = homeRow?.title
                    if (hidden != null) home.say(R.string.home_screen_row_hidden, hidden) else home.say(R.string.home_screen_row_hidden_unnamed)
                },
                onPin = { core.command(LayoutCommand.PinApp(pkg)); home.say(R.string.home_screen_pinned_app) },
                onUnpin = { core.command(LayoutCommand.UnpinApp(pkg)); home.say(R.string.home_screen_unpinned_app) },
                // The tile's place in its row now, wherever its menu was opened from.
                onMoveLeft = {
                    val at = indexInRow(ov.rowId, ov.tile.id)
                    if (at >= 0) core.command(moveTo((at - 1).coerceAtLeast(0)))
                },
                onMoveRight = {
                    val at = indexInRow(ov.rowId, ov.tile.id)
                    if (at >= 0) core.command(moveTo(at + 1))
                },
                onPinStage = { core.command(LayoutCommand.PinToStage(ov.tile.id)); home.say(R.string.home_screen_pinned_stage) },
                onUnpinStage = { core.command(LayoutCommand.UnpinFromStage(ov.tile.id)); home.say(R.string.home_screen_unpinned_stage) },
                onAppInfo = { home.perform("info:${ov.tile.id}", ov.tile.title) },
                onUninstall = { requestUninstall(context, pkg) },
                onPlay = { openPlayListing(context, pkg) },
                onDismissNotice = { core.command(LayoutCommand.DismissNotice(ov.tile.id)) },
                onGuide = { home.openOverlay(Overlay.Guide, from = ov.returnFocus) },
                canForceStop = extras.forceStop != null,
                onForceStop = { extras.forceStop?.let { action -> scope.launch { home.say(forceStop(power, action, context.resources, ov.tile.title)) } } },
                shortcuts = extras.shortcuts,
                onShortcut = { shortcut -> if (!startShortcut(context, shortcut)) home.say(R.string.home_screen_error_other, shortcut.label) },
                onAdjust = {
                    ov.tile.more?.let { more ->
                        uiSounds?.open()
                        // The tile takes focus back before its sheet opens, so its row
                        // remembers it as the tile to return to.
                        state.overlay = ov.under
                        scope.launch {
                            ov.returnFocus.requestWhenReady(6)
                            home.openOverlay(Overlay.PluginSheet(more.substringBefore(':'), more.substringAfter(':')), from = ov.returnFocus)
                        }
                    }
                },
            ),
            visibleState = visibleState,
            onDismiss = {
                if (state.overlay == ov) {
                    home.close()
                    state.overlay = ov.under
                    scope.launch { ov.returnFocus.requestWhenReady() }
                }
            },
        )
    }

    Presence(if (overlay == Overlay.About) Unit else null) { _, visibleState ->
        AboutScreen(
            qr = { address -> core.qrCode(address).getOrNull() },
            version = updates.currentVersion,
            facts = {
                listOf(
                    AboutFact(core.plugins().size, R.plurals.about_fact_plugins),
                    AboutFact(ShaderStyles.all(context, core).size, R.plurals.about_fact_scenes),
                    AboutFact(Prefs.Theme.entries.size, R.plurals.about_fact_themes),
                )
            },
            visibleState = visibleState,
            fromDonate = state.sheetLeft == Overlay.Donate,
            onDonate = {
                uiSounds?.open()
                state.sheetTrail += Overlay.About
                state.sheetLeft = null
                state.overlay = Overlay.Donate
            },
            onClose = { home.backFrom(Overlay.About) },
        )
    }

    Presence(if (overlay == Overlay.Donate) Unit else null) { _, visibleState ->
        DonateScreen(
            qr = { text -> core.qrCode(text).getOrNull() },
            installedMs = remember { runCatching { context.packageManager.getPackageInfo(context.packageName, 0).firstInstallTime }.getOrNull() },
            visibleState = visibleState,
            onClose = { home.backFrom(Overlay.Donate) },
        )
    }

    Presence(if (overlay == Overlay.Onboarding) Unit else null) { _, visibleState ->
        OnboardingScreen(
            core = core,
            prefs = prefs,
            uiPrefs = uiPrefs,
            power = power,
            visibleState = visibleState,
            say = home::say,
            onDone = {
                home.close()
                val again = state.setupFromSettings
                state.setupFromSettings = false
                onSetupDone()
                scope.launch { prefs.finishSetup() }
                isDefaultHome = isDefaultHome(context)
                if (again) {
                    // Opened from Settings, so it ends on the row that started it.
                    state.sheetLeft = Overlay.Onboarding
                    state.overlay = Overlay.SettingsPage(SettingsSection.Lounge)
                } else {
                    home.clearOverlays()
                    home.goToStage()
                }
            },
        )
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
 * draw it, and the still field otherwise and again when a scene proves too heavy.
 */
@Composable
private fun HomeBackdrop(core: CoreClient, backdrop: String, live: Boolean, say: (String) -> Unit) {
    val context = LocalContext.current
    val light = LocalLightState.current
    // Read off the main thread; the still field shows until the scene is known.
    val chosenStyle by produceState<ShaderStyle?>(null, backdrop, live) {
        value = if (!live || backdrop == Prefs.STILL_BACKDROP) null else withContext(Dispatchers.IO) { ShaderStyles.find(context, core, backdrop) }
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
    if (liveStyle != null && !liveFailed && android.os.Build.VERSION.SDK_INT >= 33) {
        LiveBackdrop(liveStyle, light, onUnusable = { why ->
            android.util.Log.w("Lounge", "background: ${liveStyle.id} falls back to the still field: $why")
            val heavy = "too heavy" in why
            heavyAt[0] = if (heavy) android.os.SystemClock.elapsedRealtime() else 0L
            liveFailed = true
            // Said once, not at every later try. A compile error's own text is for the log, not the screen (DESIGN.md §8).
            if (!told[0]) say(context.getString(if (heavy) R.string.home_screen_background_too_heavy else R.string.home_screen_background_not_drawn, liveStyle.nameIn(context.resources)))
            told[0] = true
        })
    } else {
        LightField(light)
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

private fun Overlay.isSheet(): Boolean = when (this) {
    Overlay.QuickSettings, is Overlay.SettingsPage, Overlay.StartWith, Overlay.Ambient, Overlay.PowerSetup, Overlay.TvControls, Overlay.Channels, Overlay.Rows,
    Overlay.Plugins, is Overlay.PluginDetail, is Overlay.PluginSheet, Overlay.HomeRole, Overlay.Language, Overlay.Companion, Overlay.Updates,
    Overlay.Notifications, is Overlay.NotificationDetail, Overlay.NotificationSettings, Overlay.AskAi, is Overlay.WhatsNew, Overlay.Kids, Overlay.KidsApps, Overlay.Remove,
    is Overlay.AppGroups, is Overlay.AppName, is Overlay.GroupEdit, Overlay.RemoteButtons, is Overlay.RemoteButtonJob,
    -> true
    else -> false
}

/** How deep a sheet sits, for the direction of the content shift between sheets. */
private fun Overlay.sheetDepth(): Int = when (this) {
    Overlay.QuickSettings, Overlay.TvControls, Overlay.Notifications -> 0
    is Overlay.SettingsPage -> 1
    is Overlay.PluginDetail, Overlay.PowerSetup, is Overlay.GroupEdit, is Overlay.RemoteButtonJob, Overlay.KidsApps -> 3
    // One release's notes open from the list of them, or from Updates.
    is Overlay.WhatsNew -> if (version == null) 2 else 3
    else -> 2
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
        e is tv.lounge.core.CoreException.DiskFull -> R.string.home_screen_error_storage_full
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
    return resources.getString(sentence, title)
}

/**
 * Whether [text] is already a sentence for the screen: a capital first, a full stop or question mark last.
 * A mark that opens a question, an exclamation or a quotation may come before the capital.
 */
internal fun readsAsSentence(text: String): Boolean {
    val t = text.trim()
    return t.trimStart('¿', '¡', '«', '„', '“', '"', '‹', ' ', '\u00A0').firstOrNull()?.isUpperCase() == true && (t.endsWith('.') || t.endsWith('?')) && t.length <= 400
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

/** What each right sheet shows; one function so the panel can crossfade between them. */
@Composable
private fun SheetContent(
    overlay: Overlay,
    first: FocusRequester,
    cameFrom: Overlay?,
    core: CoreClient,
    platform: AndroidPlatform,
    prefs: Prefs,
    uiPrefs: Prefs.UiPrefs,
    power: tv.lounge.power.PowerSetup,
    updates: tv.lounge.update.UpdateManager,
    powerStatus: tv.lounge.power.PowerStatus,
    theme: Prefs.Theme,
    sounds: Boolean,
    lite: Boolean?,
    reduced: Boolean?,
    showMobile: Boolean,
    isDefaultHome: Boolean,
    onHomeChanged: () -> Unit,
    say: (String) -> Unit,
    open: (Overlay) -> Unit,
    /** Takes a sheet that no longer has anything to show out of the way back. */
    forget: (Overlay) -> Unit,
    /** Leaves a sheet as Back would: for the one that opened it, or for the home. */
    back: (Overlay) -> Unit,
    /** Where the TV's sound comes out now. */
    soundOutput: () -> SoundOutput?,
    notices: StateFlow<NotificationsShown>,
    notifications: NotificationSource,
    /** The place in the list of the notification last opened. */
    notificationIndex: () -> Int,
    onNotificationIndex: (Int) -> Unit,
    /** The row focus was last on in a plugin's sheet. */
    pluginSheetRow: (Overlay.PluginSheet) -> String?,
    onPluginSheetRow: (Overlay.PluginSheet, String) -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val updateState by updates.state.collectAsStateWithLifecycle()
    val updateAuto by updates.autoCheck.collectAsStateWithLifecycle()
    when (overlay) {
        Overlay.QuickSettings, is Overlay.SettingsPage -> {
            val backdrops by produceState(emptyList<ShaderStyle>()) { value = withContext(Dispatchers.IO) { ShaderStyles.all(context, core) } }
            val liveBackdrops = LoungeTheme.visuals.shaderWallpaper && !LoungeTheme.motion.reducedMotion
            // Both wait on the core, which may still be loading, so they are read off the main thread.
            val enabledChannels by produceState(0) { value = withContext(Dispatchers.IO) { core.availableChannels().count { it.enabled } } }
            val enabledPlugins by produceState(0) { value = withContext(Dispatchers.IO) { core.plugins().count { it.enabled } } }
            var recentApps by remember { mutableStateOf(-1) }
            var appsOnly by remember { mutableStateOf<Boolean?>(null) }
            // Read again with each snapshot, so a change made on the phone shows here too.
            LaunchedEffect(Unit) {
                core.snapshots.collect {
                    val (recent, only) = withContext(Dispatchers.IO) { core.recentApps().toInt() to core.appsOnly() }
                    recentApps = recent
                    appsOnly = only
                }
            }
            // Only rows the person hid count.
            val groupCount by produceState<Int?>(null) { value = withContext(Dispatchers.IO) { core.appGroups().size } }
            val rowsHidden by produceState<Int?>(null) { value = withContext(Dispatchers.IO) { core.homeRows().count { !it.shown && it.chosen } } }
            val askOn by produceState<Boolean?>(null) { value = withContext(Dispatchers.IO) { askOn(core.askStatus(), core.plugins()) } }
            val notes = WhatsNewRow(plainVersion(updates.currentVersion), uiPrefs.loaded && uiPrefs.notesSeen != plainVersion(updates.currentVersion)) { open(Overlay.WhatsNew()) }
            CompositionLocalProvider(
                LocalOpenRemoteButtons provides { open(Overlay.RemoteButtons) },
                LocalAskRow provides AskRow(askOn) { open(Overlay.AskAi) },
                LocalWhatsNewRow provides notes,
                LocalOpenKids provides { open(Overlay.Kids) },
                LocalOpenRemove provides { open(Overlay.Remove) },
                LocalRestarts provides Restarts(power) { open(Overlay.PowerSetup) },
            ) {
                QuickSettingsSheet(
                    prefs = prefs,
                    section = (overlay as? Overlay.SettingsPage)?.section,
                    onSection = { open(Overlay.SettingsPage(it)) },
                    ui = uiPrefs,
                    onStartWith = { open(Overlay.StartWith) },
                    hasTvControls = power.hasTvControls,
                    theme = theme,
                    sounds = sounds,
                    lite = lite,
                    reducedMotion = reduced,
                    showMobileApps = showMobile,
                    isDefaultHome = isDefaultHome,
                    enabledChannels = enabledChannels,
                    enabledPlugins = enabledPlugins,
                    diagnostics = { core.diagnostics() },
                    onSetTheme = { t -> scope.launch { prefs.setTheme(t) } },
                    onSetSounds = { on -> scope.launch { prefs.setSounds(on) } },
                    onSetLite = { on -> scope.launch { prefs.setLiteMode(on) } },
                    onSetReducedMotion = { on -> scope.launch { prefs.setReducedMotion(on) } },
                    onSetShowMobileApps = { on -> scope.launch { prefs.setShowMobileApps(on) } },
                    // Settings stays open: Android's dialog comes up over it, and the rows read again on return.
                    onRequestPermission = { name -> scope.launch { withContext(Dispatchers.IO) { core.perform("permission:$name") } } },
                    say = say,
                    onChannels = { open(Overlay.Channels) },
                    onRows = { open(Overlay.Rows) },
                    onGroups = { open(Overlay.AppGroups()) },
                    soundOutput = soundOutput,
                    appsOnly = appsOnly,
                    onSetAppsOnly = { on -> appsOnly = on; core.command(LayoutCommand.SetAppsOnly(on)) },
                    groupsSummary = when (val count = groupCount) {
                        null -> ""
                        0 -> stringResource(R.string.sheets_groups_none)
                        else -> pluralStringResource(R.plurals.sheets_groups_count, count, count)
                    },
                    rowsSummary = when (val hidden = rowsHidden) {
                        null -> ""
                        0 -> stringResource(R.string.home_screen_rows_all_shown)
                        else -> pluralStringResource(R.plurals.home_screen_rows_hidden, hidden, hidden)
                    },
                    recentApps = if (recentApps < 0) 5 else recentApps,
                    onSetRecentApps = { n -> recentApps = n; core.command(LayoutCommand.SetRecentApps(n.toUInt())) },
                    onPlugins = { open(Overlay.Plugins) },
                    onCompanion = { open(Overlay.Companion) },
                    companionOn = uiPrefs.companionEnabled,
                    onRecheckHome = { onHomeChanged(); open(Overlay.HomeRole) },
                    onPowerSetup = { open(Overlay.PowerSetup) },
                    powerStatus = powerStatus,
                    onAmbient = { open(Overlay.Ambient) },
                    onSetupAgain = { open(Overlay.Onboarding) },
                    onAbout = { open(Overlay.About) },
                    onDonate = { open(Overlay.Donate) },
                    language = uiPrefs.language,
                    onLanguage = { open(Overlay.Language) },
                    screensaver = { screensaverName(power, context) },
                    onUpdates = { open(Overlay.Updates) },
                    updateStatus = updateStatusWord(updateState, updateAuto),
                    firstFocus = first,
                    cameFrom = cameFrom,
                    backdrop = uiPrefs.backdrop,
                    backdrops = backdrops,
                    liveBackdrops = liveBackdrops,
                    onSetBackdrop = { id -> scope.launch { prefs.setBackdrop(id) } },
                    notificationsOn = uiPrefs.notifications,
                    onNotifications = { open(Overlay.NotificationSettings) },
                )
            }
        }
        Overlay.StartWith -> {
            val snapshot by core.snapshots.collectAsStateWithLifecycle()
            StartWithSheet(
                snapshot = snapshot,
                chosen = uiPrefs.startAction,
                chosenTitle = uiPrefs.startTitle,
                onChoose = { action, title ->
                    scope.launch { prefs.setStartWith(action, title) }
                    back(Overlay.StartWith)
                },
                firstFocus = first,
            )
        }
        Overlay.RemoteButtons -> {
            val snapshot by core.snapshots.collectAsStateWithLifecycle()
            RemoteButtonsSheet(
                buttons = uiPrefs.remoteButtons,
                snapshot = snapshot,
                powerReady = powerStatus is tv.lounge.power.PowerStatus.Ready,
                onAllowWithPower = { power.finish { runCatching { power.run(power.remoteButtons).ok }.getOrDefault(false) } },
                onPowerSetup = { open(Overlay.PowerSetup) },
                onChange = { button -> open(Overlay.RemoteButtonJob(button)) },
                onTurnedOff = { scope.launch { prefs.setRemoteButtonsExpected(false) } },
                homeButton = uiPrefs.homeButton,
                homeButtonSeen = uiPrefs.homeButtonSeen,
                onHomeButton = { on -> scope.launch { prefs.setHomeButton(on) } },
                say = say,
                firstFocus = first,
                returnTo = (cameFrom as? Overlay.RemoteButtonJob)?.button,
            )
        }
        is Overlay.RemoteButtonJob -> {
            val snapshot by core.snapshots.collectAsStateWithLifecycle()
            val askAi by produceState(false) { value = withContext(Dispatchers.IO) { core.askStatus().ready } }
            val tellsHome by produceState(false) { value = withContext(Dispatchers.IO) { core.tellsHome() } }
            RemoteButtonJobSheet(
                button = overlay.button,
                askAi = askAi,
                tellsHome = tellsHome,
                job = RemoteButtons.find(uiPrefs.remoteButtons, overlay.button),
                snapshot = snapshot,
                onChoose = { action, title ->
                    scope.launch {
                        if (action == null) prefs.clearRemoteButton(overlay.button) else prefs.setRemoteButton(RemoteButton(overlay.button, action, title.orEmpty()))
                    }
                    back(overlay)
                },
                // The other button's choices take this one's place, so Back still leads to the list.
                onOther = { other ->
                    open(Overlay.RemoteButtonJob(other))
                    forget(overlay)
                },
                firstFocus = first,
            )
        }
        Overlay.Notifications -> {
            val shown by notices.collectAsStateWithLifecycle()
            val icons = appIconPaths(core)
            NotificationsSheet(
                shown = shown,
                iconPath = { icons[it] },
                returnTo = (cameFrom as? Overlay.NotificationDetail)?.key,
                lastIndex = notificationIndex(),
                onRead = { at, n ->
                    onNotificationIndex(at)
                    open(Overlay.NotificationDetail(n.key))
                },
                onDismissAll = {
                    val keys = shown.list.filter { it.dismissible }.map { it.key }
                    // With none left the panel closes, so the word that they went is said here.
                    if (keys.size == shown.list.size) say(context.getString(R.string.home_screen_notifications_dismissed))
                    notifications.dismiss(keys)
                },
                firstFocus = first,
            )
        }
        is Overlay.NotificationDetail -> {
            val shown by notices.collectAsStateWithLifecycle()
            NotificationDetailSheet(
                notification = shown.list.firstOrNull { it.key == overlay.key },
                onOpen = { n -> if (!notifications.open(n.key)) say(context.getString(NotificationWords.TAKEN_BACK)) },
                onPress = { n, action -> if (!notifications.press(n.key, action.index)) say(context.getString(NotificationWords.TAKEN_BACK)) },
                onDismiss = { n ->
                    if (shown.list.size == 1) say(context.getString(R.string.home_screen_notification_dismissed))
                    notifications.dismiss(listOf(n.key))
                },
                onHideApp = { n ->
                    scope.launch { prefs.setNotificationsHidden(n.packageName, true) }
                    say(context.getString(R.string.home_screen_notifications_app_hidden, n.app))
                },
                firstFocus = first,
            )
        }
        Overlay.NotificationSettings -> {
            val noticePrefs by prefs.notifications.collectAsStateWithLifecycle(Prefs.NotificationPrefs())
            val access = rememberAccessAsker(
                requestDialog = { name -> scope.launch { withContext(Dispatchers.IO) { core.perform("permission:$name") } } },
                say = say,
                onPowerSetup = { open(Overlay.PowerSetup) },
            )
            val icons = appIconPaths(core)
            // An app's name is read from Android, off the main thread; one since removed keeps its package's name.
            val hidden by produceState(emptyList<HiddenApp>(), noticePrefs.hiddenApps) {
                value = withContext(Dispatchers.IO) {
                    val pm = context.packageManager
                    noticePrefs.hiddenApps
                        .map { pkg -> HiddenApp(pkg, runCatching { pm.getApplicationLabel(pm.getApplicationInfo(pkg, 0)).toString() }.getOrDefault(pkg)) }
                        .sortedBy { it.name.lowercase() }
                }
            }
            NotificationSettingsSheet(
                on = noticePrefs.shown,
                allowed = access.isOn(Access.NowPlaying),
                hidden = hidden,
                iconPath = { icons[it] },
                onSet = { on -> scope.launch { prefs.setNotifications(on) } },
                onAllow = { access.ask(Access.NowPlaying) },
                onShow = { app -> scope.launch { prefs.setNotificationsHidden(app.packageName, false) } },
                firstFocus = first,
            )
        }
        Overlay.Updates -> UpdatesSheet(updates = updates, onNotes = { version -> open(Overlay.WhatsNew(version)) }, firstFocus = first, fromNotes = cameFrom is Overlay.WhatsNew)
        Overlay.Kids -> KidsSheet(
            core = core,
            power = power,
            held = uiPrefs.kidsHeld,
            homeButtonWorks = uiPrefs.homeButton && uiPrefs.homeButtonSeen,
            apps = core.snapshots.collectAsStateWithLifecycle().value.allApps,
            onApps = { open(Overlay.KidsApps) },
            onCode = { open(Overlay.KidsCode(setting = true)) },
            onPowerSetup = { open(Overlay.PowerSetup) },
            say = say,
            firstFocus = first,
            cameFrom = cameFrom,
        )
        Overlay.KidsApps -> KidsAppsSheet(core = core, apps = core.snapshots.collectAsStateWithLifecycle().value.allApps, firstFocus = first)
        is Overlay.WhatsNew -> WhatsNewSheet(
            version = overlay.version,
            updates = updates,
            prefs = prefs,
            onRelease = { version -> open(Overlay.WhatsNew(version)) },
            firstFocus = first,
            cameFrom = cameFrom,
        )
        Overlay.Ambient -> AmbientSheet(
            power = power,
            prefs = prefs,
            core = core,
            onPowerSetup = { open(Overlay.PowerSetup) },
            onPreview = { open(Overlay.AmbientPreview) },
            firstFocus = first,
            fromPreview = cameFrom == Overlay.AmbientPreview,
        )
        Overlay.Remove -> RemoveSheet(
            power = power,
            prefs = prefs,
            onPowerSetup = { open(Overlay.PowerSetup) },
            onHomeChanged = onHomeChanged,
            firstFocus = first,
        )
        Overlay.PowerSetup -> PowerSetupSheet(power = power, onHomeRoleChanged = onHomeChanged, onForgotten = { scope.launch { prefs.forgetPowerExpected() } }, say = say, firstFocus = first)
        Overlay.TvControls -> TvControlsSheet(
            power = power,
            deviceName = android.os.Build.MODEL,
            onKey = { key -> runCatching { platform.sendKey(key) } },
            onPowerSetup = { open(Overlay.PowerSetup) },
            firstFocus = first,
            soundOutput = soundOutput,
        )
        Overlay.Channels -> {
            var channels by remember { mutableStateOf<List<tv.lounge.core.ChannelInfo>?>(null) }
            LaunchedEffect(Unit) { channels = withContext(Dispatchers.IO) { core.availableChannels() } }
            ChannelsSheet(
                channels = channels,
                onToggle = { ch ->
                    core.command(if (ch.enabled) LayoutCommand.DisableChannel(ch.id) else LayoutCommand.EnableChannel(ch.id))
                    channels = channels?.map { if (it.id == ch.id) it.copy(enabled = !it.enabled) else it }
                },
                firstFocus = first,
            )
        }
        is Overlay.AppName -> AppNameSheet(core = core, app = overlay.app, firstFocus = first)
        is Overlay.AppGroups -> {
            var groups by remember { mutableStateOf<List<tv.lounge.core.GroupInfo>?>(null) }
            val edits = remember { intArrayOf(0) }
            suspend fun reload() {
                val began = edits[0]
                val read = withContext(Dispatchers.IO) { core.appGroups() }
                if (edits[0] == began) groups = read
            }
            LaunchedEffect(Unit) { core.snapshots.collect { reload() } }
            fun edited() {
                edits[0]++
                scope.launch { kotlinx.coroutines.delay(400); reload() }
            }
            val pkg = overlay.app?.id?.removePrefix("app:")
            val snapshot by core.snapshots.collectAsStateWithLifecycle()
            // A group counts the apps its row would show, as the row editor does.
            val onTv = remember(snapshot.allApps) { snapshot.allApps.filter { !it.hidden }.map { it.id.removePrefix("app:") }.toSet().takeIf { it.isNotEmpty() } }
            GroupsSheet(
                app = overlay.app,
                groups = groups,
                onTv = onTv,
                onToggle = { group, add ->
                    if (pkg != null) {
                        edited()
                        core.command(if (add) LayoutCommand.AddToGroup(group.id, pkg) else LayoutCommand.RemoveFromGroup(group.id, pkg))
                        groups = groups?.map { if (it.id == group.id) it.copy(apps = if (add) it.apps + pkg else it.apps - pkg) else it }
                    }
                },
                onOpen = { group -> open(Overlay.GroupEdit(group.id)) },
                onCreate = { name ->
                    edited()
                    core.command(LayoutCommand.CreateGroup(name, pkg))
                },
                firstFocus = first,
                returnTo = (cameFrom as? Overlay.GroupEdit)?.groupId,
            )
        }
        is Overlay.GroupEdit -> {
            var group by remember { mutableStateOf<tv.lounge.core.GroupInfo?>(null) }
            var read by remember { mutableStateOf(false) }
            val edits = remember { intArrayOf(0) }
            val snapshot by core.snapshots.collectAsStateWithLifecycle()
            suspend fun reload() {
                val began = edits[0]
                val found = withContext(Dispatchers.IO) { core.appGroups() }.firstOrNull { it.id == overlay.groupId }
                if (edits[0] == began) {
                    group = found
                    read = true
                }
            }
            LaunchedEffect(Unit) { core.snapshots.collect { reload() } }
            fun edited() {
                edits[0]++
                scope.launch { kotlinx.coroutines.delay(400); reload() }
            }
            var deleting by remember { mutableStateOf(false) }
            // A group deleted from the phone leaves nothing to edit here.
            LaunchedEffect(read, group == null) {
                if (read && group == null && !deleting) back(overlay)
            }
            group?.let { shown ->
                GroupSheet(
                    group = shown,
                    apps = snapshot.allApps,
                    onRename = { name ->
                        edited()
                        core.command(LayoutCommand.RenameGroup(shown.id, name))
                        group = group?.copy(name = name.trim())
                    },
                    onToggle = { app, add ->
                        val pkg = app.id.removePrefix("app:")
                        edited()
                        core.command(if (add) LayoutCommand.AddToGroup(shown.id, pkg) else LayoutCommand.RemoveFromGroup(shown.id, pkg))
                        group = group?.let { now -> now.copy(apps = if (add) now.apps + pkg else now.apps - pkg) }
                    },
                    onDelete = {
                        deleting = true
                        core.command(LayoutCommand.DeleteGroup(shown.id))
                        say(context.getString(R.string.home_screen_group_deleted, shown.name))
                        back(overlay)
                    },
                    firstFocus = first,
                )
            }
        }
        Overlay.Rows -> {
            var rows by remember { mutableStateOf<List<tv.lounge.core.RowInfo>?>(null) }
            var hidden by remember { mutableStateOf<List<tv.lounge.core.ItemRef>?>(null) }
            var sources by remember { mutableStateOf<List<tv.lounge.core.SourceInfo>?>(null) }
            // Each change is shown at once; a read that began before a later change is thrown away,
            // so it cannot put the older state back on screen.
            val edits = remember { intArrayOf(0) }
            suspend fun reload() {
                val began = edits[0]
                val (r, h, s) = withContext(Dispatchers.IO) { Triple(core.homeRows(), core.hiddenItems(), core.continueSources()) }
                if (edits[0] == began) {
                    rows = r
                    hidden = h
                    sources = s
                }
            }
            // A change that alters nothing on screen publishes no snapshot, so the list is also
            // read again a moment after each command has had its turn.
            LaunchedEffect(Unit) { core.snapshots.collect { reload() } }
            fun edited() {
                edits[0]++
                scope.launch { kotlinx.coroutines.delay(400); reload() }
            }
            RowsSheet(
                rows = rows,
                hidden = hidden,
                sources = sources,
                onToggle = { row ->
                    val shown = rows?.firstOrNull { it.id == row.id }?.shown ?: row.shown
                    edited()
                    core.command(if (shown) LayoutCommand.HideRow(row.id) else LayoutCommand.ShowRow(row.id))
                    rows = rows?.map { if (it.id == row.id) it.copy(shown = !shown, chosen = true) else it }
                },
                onMove = { row, to ->
                    edited()
                    core.command(LayoutCommand.MoveRow(row.id, to.toUInt()))
                    rows = rows?.let { list ->
                        val moved = list.filter { it.id != row.id }.toMutableList()
                        moved.add(to.coerceIn(0, moved.size), row)
                        moved
                    }
                },
                onResetOrder = {
                    edited()
                    core.command(LayoutCommand.SetRowOrder(emptyList()))
                },
                onShowItem = { item ->
                    edited()
                    core.command(LayoutCommand.UnhideItem(item.id))
                    hidden = hidden?.filter { it.id != item.id }
                },
                onToggleSource = { source ->
                    val shown = sources?.firstOrNull { it.id == source.id }?.shown ?: source.shown
                    edited()
                    core.command(if (shown) LayoutCommand.MuteProvider(source.id) else LayoutCommand.UnmuteProvider(source.id))
                    // One that brings nothing is only listed while it is hidden.
                    sources = sources?.filter { it.id != source.id || shown || it.count > 0u }?.map { if (it.id == source.id) it.copy(shown = !shown) else it }
                },
                firstFocus = first,
            )
        }
        Overlay.Plugins -> PluginsSheet(core = core, onOpen = { id -> open(Overlay.PluginDetail(id)) }, firstFocus = first, cameFrom = cameFrom)
        is Overlay.PluginSheet -> PluginSheetContent(
            core = core,
            plugin = overlay.plugin,
            id = overlay.id,
            firstFocus = first,
            cameFrom = (cameFrom as? Overlay.PluginSheet)?.takeIf { it.plugin == overlay.plugin }?.id,
            // Only on the way back: a sheet opened afresh starts at its top.
            leftOn = if (cameFrom != null) pluginSheetRow(overlay) else null,
            onRowFocused = { row -> onPluginSheetRow(overlay, row) },
            changes = core.snapshots,
            say = say,
            onOpen = { sheet -> open(Overlay.PluginSheet(overlay.plugin, sheet)) },
        )
        is Overlay.PluginDetail -> PluginDetailSheet(
            core = core,
            pluginId = overlay.id,
            // The page of a removed plugin has nothing to go back to.
            onRemoved = { open(Overlay.Plugins); forget(overlay) },
            say = say,
            firstFocus = first,
        )
        Overlay.AskAi -> AskSheet(
            core = core,
            prefs = prefs,
            ui = uiPrefs,
            onModel = { id -> open(Overlay.PluginDetail(id)) },
            onChoose = { id -> open(Overlay.PluginSheet(id, ASK_MODEL_SHEET)) },
            firstFocus = first,
            cameFrom = cameFrom,
        )
        Overlay.Language -> LanguageSheet(
            chosen = uiPrefs.language,
            onChoose = { tag -> scope.launch { prefs.setLanguage(tag) } },
            firstFocus = first,
        )
        Overlay.HomeRole -> {
            val holds = LocalHoldWatch.current
            val takeHome by produceState(emptyList<tv.lounge.power.PowerAction>(), isDefaultHome) { value = withContext(Dispatchers.IO) { power.takeHome() } }
            val homesOff by produceState(emptyList<String>(), isDefaultHome) { value = withContext(Dispatchers.IO) { power.homesOff().map { it.label } } }
            HomeRoleSheet(
                isDefaultHome = isDefaultHome,
                packageName = context.packageName,
                powerReady = powerStatus is tv.lounge.power.PowerStatus.Ready,
                takeHome = takeHome,
                homesOff = homesOff,
                onDoItNow = {
                    scope.launch {
                        runCatching { power.runAll(takeHome.ifEmpty { listOf(power.homeRole) }) }
                            .onSuccess { if (!isDefaultHome(context)) say(context.getString(HOME_NOT_TAKEN)) }
                            .onFailure { say((it as? tv.lounge.power.PrivilegedException)?.message ?: context.getString(HOME_NOT_TAKEN)) }
                        onHomeChanged()
                        holds?.check()
                    }
                },
                onPowerSetup = { open(Overlay.PowerSetup) },
                homeButton = uiPrefs.homeButton,
                onHomeButton = { open(Overlay.RemoteButtons) },
                onRecheck = onHomeChanged,
                firstFocus = first,
            )
        }
        Overlay.Companion -> CompanionSheet(
            core = core,
            enabled = uiPrefs.companionEnabled,
            onSetEnabled = { on -> scope.launch { prefs.setCompanionEnabled(on) } },
            firstFocus = first,
        )
        else -> Unit
    }
}

/** Each installed app's icon as the home keeps it, by package. */
@Composable
private fun appIconPaths(core: CoreClient): Map<String, String> {
    val snapshot by core.snapshots.collectAsStateWithLifecycle()
    return remember(snapshot.allApps) { snapshot.allApps.mapNotNull { t -> t.iconPath?.let { t.id.removePrefix("app:") to it } }.toMap() }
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
        stripRequester = state::stripRequester,
        stripFocus = { state.stripFocus() },
        playbillFocus = state.playbillFocus,
        upFocus = state.topBarFocus,
        onPlaybillFocusChanged = { state.playbillFocused = it },
        onStripFocused = { index, tile ->
            if (state.stageTileId != tile.id || state.focusedRowId != null) uiSounds?.tick()
            state.stageTileId = tile.id
            state.stageIndex = index
            state.focusedRowId = null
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
