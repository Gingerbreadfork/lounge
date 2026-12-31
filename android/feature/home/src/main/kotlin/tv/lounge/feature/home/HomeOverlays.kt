package tv.lounge.feature.home

import kotlinx.coroutines.flow.first
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animate
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.foundation.background
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.input.key.key
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import tv.lounge.core.CoreClient
import tv.lounge.core.HomeSnapshot
import tv.lounge.core.LayoutCommand
import tv.lounge.design.LoungeTheme
import tv.lounge.design.Presence
import tv.lounge.design.sounds
import tv.lounge.platform.AndroidPlatform
import tv.lounge.platform.NotificationSource
import tv.lounge.platform.Prefs
import tv.lounge.feature.home.about.AboutFact
import tv.lounge.feature.home.about.AboutScreen
import tv.lounge.feature.home.about.DonateScreen
import tv.lounge.feature.home.about.shown
import tv.lounge.feature.home.apps.AllAppsScreen
import tv.lounge.feature.home.apps.groupOfRow
import tv.lounge.feature.home.apps.openPlayListing
import tv.lounge.feature.home.apps.requestUninstall
import tv.lounge.feature.home.ask.AskHost
import tv.lounge.feature.home.notifications.NotificationsShown
import tv.lounge.feature.home.plugins.LivePictureScreen
import tv.lounge.feature.home.screensaver.AmbientPreviewKeys
import tv.lounge.feature.home.screensaver.Screensaver
import tv.lounge.feature.home.screensaver.ShaderStyles
import tv.lounge.feature.home.screensaver.words
import tv.lounge.feature.home.search.SearchScreen
import tv.lounge.feature.home.search.VoicePanel
import tv.lounge.feature.home.search.listensHere
import tv.lounge.feature.home.settings.SettingsSection
import tv.lounge.feature.home.sheets.RightSheet
import tv.lounge.feature.home.tv.GuideSheet
import tv.lounge.feature.home.tv.SoundOutput
import tv.lounge.feature.home.tv.soundChoiceIntent

/**
 * Everything that opens over the home: the screensaver's preview, the sheets, the full pages,
 * Search, All apps, the listening panel, a tile's menu and the setup steps. Each stays composed
 * through its exit so it can animate out.
 */
@Composable
internal fun HomeOverlays(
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
    val allAppsOpen = overlay == Overlay.AllApps || menu?.under == Overlay.AllApps || Overlay.AllApps in state.sheetTrail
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

    // Under the sheets, since the guide to becoming the home opens over the step that leads to it.
    Presence(if (state.inSetup) Unit else null) { _, visibleState ->
        OnboardingScreen(
            core = core,
            prefs = prefs,
            uiPrefs = uiPrefs,
            power = power,
            visibleState = visibleState,
            covered = overlay != Overlay.Onboarding,
            say = home::say,
            onHomeWays = {
                uiSounds?.open()
                state.sheetTrail += Overlay.Onboarding
                state.sheetLeft = null
                state.overlay = Overlay.HomeRole
            },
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

    // Under the sheets, since one opened from an app's menu leaves All apps where it was.
    Presence(if (allAppsOpen) Unit else null) { _, visibleState ->
        CompositionLocalProvider(LocalPhoneText provides phoneText) {
            AllAppsScreen(
                apps = snapshot.allApps,
                sort = uiPrefs.allAppsSort,
                onSetSort = { s -> scope.launch { prefs.setAllAppsSort(s) } },
                visibleState = visibleState,
                covered = overlay != Overlay.AllApps,
                underSheet = menu == null && overlay != Overlay.AllApps,
                heldTileId = { heldMenu()?.tile?.id },
                onTileClick = { home.perform(it) },
                onTileLongPress = { tile, bounds, fr -> home.openMenu(tile, "allapps", bounds, fr) },
                onClose = { home.closeOverlay() },
            )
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
                    memory = state.sheetMemory,
                    scope = scope,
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
            sound = sound.value,
            // Kids mode offers no way into the TV's settings.
            onSound = remember(context, sound.value?.wireless, snapshot.kids) { soundChoiceIntent(context, paired = sound.value?.wireless == true).takeUnless { snapshot.kids } }
                ?.let { to -> { uiSounds?.open(); runCatching { context.startActivity(to) } } },
        )
    }

    Presence(if (searchOpen) Unit else null) { _, visibleState ->
        CompositionLocalProvider(LocalPhoneText provides phoneText, LocalPendingPresses provides state.pending, LocalTileMenus provides !snapshot.kids) {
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
                searchPlugins = core::searchPluginsAsFound,
                again = searchAgain(),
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
                            scope.launch { home.focusBack(state.bringBack(ov.returnFocus), ov.under) }
                            listen()
                        }
                    }
                },
                onDone = { tiles, words, undo ->
                    if (state.overlay == ov) {
                        if (ov.under == Overlay.None) state.opener = ov.returnFocus
                        home.closeOverlay(sound = tiles.isEmpty())
                        tiles.forEach { home.perform(it) }
                        when {
                            words == null -> Unit
                            undo == null -> home.say(words)
                            // The panel has closed to the home, wherever it was opened from.
                            else -> home.undo.make(words, Overlay.None) {
                                core.command(undo)
                                home.say(R.string.home_screen_undone)
                            }
                        }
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
                        scope.launch { home.focusBack(state.bringBack(ov.returnFocus), ov.under) }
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
                        scope.launch { home.focusBack(state.bringBack(ov.returnFocus), ov.under) }
                        listen()
                    }
                }
            },
            onDismiss = {
                if (state.overlay == ov) {
                    home.close()
                    state.overlay = ov.under
                    scope.launch { home.focusBack(state.bringBack(ov.returnFocus), ov.under) }
                }
            },
        )
    }

    LaunchedEffect(overlay) { home.undo.opened(overlay) }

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
                val from = state.bringBack(ov.returnFocus)
                from.requestWhenReady(6)
                // Something else may have opened meanwhile, such as Kids mode starting.
                if (state.overlay != ov.under) return@launch
                if (ov.under == Overlay.AllApps) {
                    home.openOverlay(sheet)
                    state.sheetTrail += ov.under
                } else {
                    home.openOverlay(sheet, from = from)
                }
            }
        }
        /** Says [text], and lets Back put back what [hide] hides with [show] while it is said. */
        fun hide(hide: LayoutCommand, show: LayoutCommand, text: String, tileId: String? = ov.tile.id) {
            core.command(hide)
            home.undo.make(text, ov.under) {
                core.command(show)
                home.say(R.string.home_screen_undone)
                if (ov.under == Overlay.None) scope.launch { home.shownAgain(tileId, ov.rowId) }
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
                onHide = { hide(LayoutCommand.HideItem(ov.tile.id), LayoutCommand.UnhideItem(ov.tile.id), context.getString(R.string.home_screen_hidden)) },
                onShow = { core.command(LayoutCommand.UnhideItem(ov.tile.id)); home.say(R.string.home_screen_shown) },
                onHideAllFrom = {
                    ov.tile.provider?.let { hide(LayoutCommand.MuteProvider(it), LayoutCommand.UnmuteProvider(it), context.getString(R.string.home_screen_source_hidden, ov.tile.providerName.orEmpty())) }
                },
                onHideRow = {
                    val hidden = homeRow?.title
                    val text = if (hidden != null) context.getString(R.string.home_screen_row_hidden, hidden) else context.getString(R.string.home_screen_row_hidden_unnamed)
                    hide(LayoutCommand.HideRow(ov.rowId), LayoutCommand.ShowRow(ov.rowId), text, tileId = null)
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
                onGuide = { home.openOverlay(Overlay.Guide, from = state.whereNow(ov.returnFocus)) },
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
                            val from = state.bringBack(ov.returnFocus)
                            from.requestWhenReady(6)
                            home.openOverlay(Overlay.PluginSheet(more.substringBefore(':'), more.substringAfter(':')), from = from)
                        }
                    }
                },
            ),
            visibleState = visibleState,
            onDismiss = {
                if (state.overlay == ov) {
                    home.close()
                    state.overlay = ov.under
                    scope.launch { home.focusBack(state.bringBack(ov.returnFocus), ov.under) }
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
}

/** How deep a sheet sits, for the direction of the content shift between sheets. */
private fun Overlay.sheetDepth(): Int = when (this) {
    Overlay.QuickSettings, Overlay.TvControls, Overlay.Notifications -> 0
    is Overlay.SettingsPage -> 1
    is Overlay.PluginDetail, Overlay.PowerSetup, is Overlay.GroupEdit, is Overlay.RemoteButtonJob, is Overlay.KidsApps, is Overlay.OwnTheme -> 3
    // One release's notes open from the list of them, or from Updates.
    is Overlay.WhatsNew -> if (version == null) 2 else 3
    else -> 2
}
