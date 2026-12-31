package tv.lounge.feature.home

import kotlinx.coroutines.flow.first
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.input.key.key
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import tv.lounge.core.CoreClient
import tv.lounge.core.LayoutCommand
import tv.lounge.design.LoungeTheme
import tv.lounge.design.OwnRoom
import tv.lounge.design.sounds
import tv.lounge.platform.AndroidPlatform
import tv.lounge.platform.HomeButton
import tv.lounge.platform.NotificationSource
import tv.lounge.platform.Prefs
import tv.lounge.platform.RemoteButton
import tv.lounge.platform.RemoteButtonKeys
import tv.lounge.platform.RemoteButtons
import tv.lounge.feature.home.about.LocalWhatsNewRow
import tv.lounge.feature.home.about.UpdatesSheet
import tv.lounge.feature.home.about.WhatsNewRow
import tv.lounge.feature.home.about.WhatsNewSheet
import tv.lounge.feature.home.about.plainVersion
import tv.lounge.feature.home.about.shown
import tv.lounge.feature.home.about.updateStatusWord
import tv.lounge.feature.home.apps.AppNameSheet
import tv.lounge.feature.home.apps.GroupSheet
import tv.lounge.feature.home.apps.GroupsSheet
import tv.lounge.feature.home.apps.nameOrder
import tv.lounge.feature.home.ask.ASK_MODEL_SHEET
import tv.lounge.feature.home.ask.AskRow
import tv.lounge.feature.home.ask.AskSheet
import tv.lounge.feature.home.ask.LocalAskRow
import tv.lounge.feature.home.ask.askOn
import tv.lounge.feature.home.kids.KidsAppsSheet
import tv.lounge.feature.home.kids.KidsSheet
import tv.lounge.feature.home.kids.LocalOpenKids
import tv.lounge.feature.home.notifications.HiddenApp
import tv.lounge.feature.home.notifications.NotificationDetailSheet
import tv.lounge.feature.home.notifications.NotificationSettingsSheet
import tv.lounge.feature.home.notifications.NotificationWords
import tv.lounge.feature.home.notifications.NotificationsSheet
import tv.lounge.feature.home.notifications.NotificationsShown
import tv.lounge.feature.home.phone.CompanionSheet
import tv.lounge.feature.home.plugins.PluginDetailSheet
import tv.lounge.feature.home.plugins.PluginSheetContent
import tv.lounge.feature.home.plugins.PluginsSheet
import tv.lounge.feature.home.screensaver.AmbientSheet
import tv.lounge.feature.home.screensaver.ShaderStyles
import tv.lounge.feature.home.screensaver.screensaverName
import tv.lounge.feature.home.settings.Access
import tv.lounge.feature.home.settings.HOME_NOT_TAKEN
import tv.lounge.feature.home.settings.HomeRoleSheet
import tv.lounge.feature.home.settings.LanguageSheet
import tv.lounge.feature.home.settings.LiteSheet
import tv.lounge.feature.home.settings.OwnThemeSheet
import tv.lounge.feature.home.settings.OwnThemesSheet
import tv.lounge.feature.home.settings.SettingsSection
import tv.lounge.feature.home.settings.SoundsSheet
import tv.lounge.feature.home.settings.tvSoundsOn
import tv.lounge.feature.home.settings.LocalHoldWatch
import tv.lounge.feature.home.settings.LocalOpenRemoteButtons
import tv.lounge.feature.home.settings.LocalOpenRemove
import tv.lounge.feature.home.settings.LocalRestarts
import tv.lounge.feature.home.settings.QuickSettingsSheet
import tv.lounge.feature.home.settings.RemoteButtonJobSheet
import tv.lounge.feature.home.settings.RemoteButtonsSheet
import tv.lounge.feature.home.settings.RemoveSheet
import tv.lounge.feature.home.settings.Restarts
import tv.lounge.feature.home.settings.rememberAccessAsker
import tv.lounge.feature.home.sheets.SheetMemory
import tv.lounge.feature.home.tv.ChannelsSheet
import tv.lounge.feature.home.tv.PowerSetupSheet
import tv.lounge.feature.home.tv.SoundOutput
import tv.lounge.feature.home.tv.StartWithSheet
import tv.lounge.feature.home.tv.TvControlsSheet
import tv.lounge.feature.home.tv.soundOutput

/** What each right sheet shows; one function so the panel can crossfade between them. */
@Composable
internal fun SheetContent(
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
    sounds: Boolean?,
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
    memory: SheetMemory,
    /** Outlives the sheet, so a choice made as it closes is still saved. */
    scope: CoroutineScope,
) {
    val context = LocalContext.current
    val updateState by updates.state.collectAsStateWithLifecycle()
    val updateMode by updates.mode.collectAsStateWithLifecycle()
    when (overlay) {
        Overlay.QuickSettings, is Overlay.SettingsPage -> {
            val section = (overlay as? Overlay.SettingsPage)?.section
            val liveBackdrops = LoungeTheme.visuals.shaderWallpaper && !LoungeTheme.motion.reducedMotion
            // Each page reads what it shows. The core may still be loading, so nothing is read on the main thread.
            LaunchedEffect(Unit) {
                when (section) {
                    null -> {
                        val (plugins, ask) = withContext(Dispatchers.IO) { core.plugins() to core.askStatus() }
                        memory.plugins = plugins
                        memory.askStatus = ask
                    }
                    SettingsSection.Home -> {
                        launch { memory.channels = memory.settled { core.availableChannels() } }
                        launch { memory.groups = memory.settled { core.appGroups() } }
                        launch { memory.rows = memory.settled { core.homeRows() } }
                        // Read again with each snapshot, so a change made on the phone shows here too.
                        core.snapshots.collect {
                            val (recent, only) = memory.settled { core.recentApps().toInt() to core.appsOnly() }
                            memory.recentApps = recent
                            memory.appsOnly = only
                        }
                    }
                    SettingsSection.Look -> memory.scenes = withContext(Dispatchers.IO) { ShaderStyles.all(context, core).map { it.copy(source = "", values = emptyList()) } }
                    else -> Unit
                }
            }
            val askOn = memory.askStatus?.let { status -> memory.plugins?.let { askOn(status, it) } }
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
                    section = section,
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
                    enabledChannels = memory.channels?.count { it.enabled },
                    enabledPlugins = memory.plugins?.count { it.enabled },
                    diagnostics = { core.diagnostics() },
                    onSetTheme = { t -> scope.launch { prefs.setTheme(t) } },
                    onSounds = { open(Overlay.Sounds) },
                    onLite = { open(Overlay.Lite) },
                    onOwnThemes = { open(Overlay.OwnThemes) },
                    onSetReducedMotion = { on -> scope.launch { prefs.setReducedMotion(on) } },
                    onSetShowMobileApps = { on -> scope.launch { prefs.setShowMobileApps(on) } },
                    // Settings stays open: Android's dialog comes up over it, and the rows read again on return.
                    onRequestPermission = { name -> scope.launch { withContext(Dispatchers.IO) { core.perform("permission:$name") } } },
                    say = say,
                    onChannels = { open(Overlay.Channels) },
                    onRows = { open(Overlay.Rows) },
                    onGroups = { open(Overlay.AppGroups()) },
                    soundOutput = soundOutput,
                    appsOnly = memory.appsOnly,
                    onSetAppsOnly = { on -> memory.edited(); memory.appsOnly = on; core.command(LayoutCommand.SetAppsOnly(on)) },
                    groupsSummary = when (val count = memory.groups?.size) {
                        null -> ""
                        0 -> stringResource(R.string.sheets_groups_none)
                        else -> pluralStringResource(R.plurals.sheets_groups_count, count, count)
                    },
                    // Only rows the person hid count.
                    rowsSummary = when (val hidden = memory.rows?.count { !it.shown && it.chosen }) {
                        null -> ""
                        0 -> stringResource(R.string.home_screen_rows_all_shown)
                        else -> pluralStringResource(R.plurals.home_screen_rows_hidden, hidden, hidden)
                    },
                    recentApps = memory.recentApps,
                    onSetRecentApps = { n -> memory.edited(); memory.recentApps = n; core.command(LayoutCommand.SetRecentApps(n.toUInt())) },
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
                    updateStatus = updateStatusWord(updateState, updateMode),
                    firstFocus = first,
                    cameFrom = cameFrom,
                    backdrop = uiPrefs.backdrop,
                    backdrops = memory.scenes,
                    memory = memory,
                    liveBackdrops = liveBackdrops,
                    flatBackdrops = !LoungeTheme.motion.reducedMotion,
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
            LaunchedEffect(Unit) {
                val (ask, tells) = withContext(Dispatchers.IO) { core.askStatus() to core.tellsHome() }
                memory.askStatus = ask
                memory.tellsHome = tells
            }
            RemoteButtonJobSheet(
                button = overlay.button,
                askAi = memory.askStatus?.ready == true,
                tellsHome = memory.tellsHome == true,
                tvControls = !power.hasTvControls || uiPrefs.showTvControls,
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
            val noticePrefs by prefs.notifications.collectAsStateWithLifecycle(Prefs.NotificationPrefs(shown = uiPrefs.notifications))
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
                        .sortedWith(compareBy(nameOrder(namesLanguage(context.resources))) { it.name })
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
        Overlay.Updates -> UpdatesSheet(updates = updates, onNotes = { version -> open(Overlay.WhatsNew(version)) }, firstFocus = first, fromNotes = cameFrom is Overlay.WhatsNew, onPowerSetup = { open(Overlay.PowerSetup) })
        Overlay.Kids -> KidsSheet(
            core = core,
            power = power,
            held = uiPrefs.kidsHeld,
            homeButtonWorks = uiPrefs.homeButton && uiPrefs.homeButtonSeen,
            apps = core.snapshots.collectAsStateWithLifecycle().value.allApps,
            onApps = { fromStart -> open(Overlay.KidsApps(fromStart)) },
            onCode = { fromStart -> open(Overlay.KidsCode(setting = true, fromStart = fromStart)) },
            onPowerSetup = { open(Overlay.PowerSetup) },
            say = say,
            firstFocus = first,
            cameFrom = cameFrom,
        )
        is Overlay.KidsApps -> KidsAppsSheet(core = core, apps = core.snapshots.collectAsStateWithLifecycle().value.allApps, say = say, firstFocus = first)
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
        Overlay.Lite -> LiteSheet(
            lite = uiPrefs.liteMode,
            kept = uiPrefs.liteKeeps,
            onSetLite = { on -> scope.launch { prefs.setLiteMode(on) } },
            onKeep = { keep, kept -> scope.launch { prefs.setLiteKeep(keep, kept) } },
            firstFocus = first,
        )
        Overlay.OwnThemes -> {
            // A second press while a theme is being made would make the same one again.
            var making by remember { mutableStateOf(false) }
            OwnThemesSheet(
                themes = uiPrefs.ownThemes,
                inUse = uiPrefs.ownTheme?.id,
                onOpen = { theme ->
                    scope.launch { prefs.useOwnTheme(theme.id) }
                    open(Overlay.OwnTheme(theme.id))
                },
                onMake = {
                    val id = Prefs.OwnTheme.freeId(uiPrefs.ownThemes)
                    if (id != null && !making) {
                        making = true
                        // One of the person's own themes is copied as it is. A built-in one starts the nearest room to it.
                        val room = uiPrefs.ownTheme?.ownRoom() ?: OwnRoom.nearest(uiPrefs.palette())
                        val made = Prefs.OwnTheme(id, context.getString(R.string.own_theme_default_name, id.toInt()), room.spec)
                        scope.launch {
                            val kept = prefs.addOwnTheme(made, use = true)
                            making = false
                            if (kept) open(Overlay.OwnTheme(id))
                        }
                    }
                },
                firstFocus = first,
                returnTo = (cameFrom as? Overlay.OwnTheme)?.id,
            )
        }
        is Overlay.OwnTheme -> {
            val theme = uiPrefs.ownThemes.firstOrNull { it.id == overlay.id }
            // A theme deleted from elsewhere leaves nothing to change here.
            LaunchedEffect(theme == null, uiPrefs.loaded) { if (theme == null && uiPrefs.loaded) back(overlay) }
            theme?.let { shown ->
                OwnThemeSheet(
                    theme = shown,
                    onRoom = { how -> scope.launch { prefs.changeOwnTheme(shown.id) { it.copy(room = how(it.ownRoom()).spec) } } },
                    onRename = { name -> scope.launch { prefs.changeOwnTheme(shown.id) { it.copy(name = name) } } },
                    onDelete = { scope.launch { if (prefs.deleteOwnTheme(shown.id)) say(context.getString(R.string.own_theme_deleted, shown.name)) } },
                    firstFocus = first,
                )
            }
        }
        Overlay.Sounds -> SoundsSheet(
            ui = uiPrefs,
            onSetSounds = { on -> scope.launch { prefs.setSounds(on) } },
            onSetVolume = { volume -> scope.launch { prefs.setSoundsVolume(volume) } },
            onSetSound = { sound, on -> scope.launch { prefs.setSound(sound, on) } },
            firstFocus = first,
            tvSounds = tvSoundsOn(),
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
            LaunchedEffect(Unit) { memory.channels = memory.settled { core.availableChannels() } }
            ChannelsSheet(
                channels = memory.channels,
                onToggle = { ch ->
                    memory.edited()
                    core.command(if (ch.enabled) LayoutCommand.DisableChannel(ch.id) else LayoutCommand.EnableChannel(ch.id))
                    memory.channels = memory.channels?.map { if (it.id == ch.id) it.copy(enabled = !it.enabled) else it }
                },
                firstFocus = first,
            )
        }
        is Overlay.AppName -> AppNameSheet(core = core, app = overlay.app, firstFocus = first)
        is Overlay.AppGroups -> {
            suspend fun reload() {
                memory.groups = memory.settled { core.appGroups() }
            }
            LaunchedEffect(Unit) { core.snapshots.collect { reload() } }
            fun edited() {
                memory.edited()
                scope.launch { reload() }
            }
            val pkg = overlay.app?.id?.removePrefix("app:")
            val snapshot by core.snapshots.collectAsStateWithLifecycle()
            // A group counts the apps its row would show, as the row editor does.
            val onTv = remember(snapshot.allApps) { snapshot.allApps.filter { !it.hidden }.map { it.id.removePrefix("app:") }.toSet().takeIf { it.isNotEmpty() } }
            GroupsSheet(
                app = overlay.app,
                groups = memory.groups,
                onTv = onTv,
                onToggle = { group, add ->
                    if (pkg != null) {
                        edited()
                        core.command(if (add) LayoutCommand.AddToGroup(group.id, pkg) else LayoutCommand.RemoveFromGroup(group.id, pkg))
                        memory.groups = memory.groups?.map { if (it.id == group.id) it.copy(apps = if (add) it.apps + pkg else it.apps - pkg) else it }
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
            var group by remember { mutableStateOf(memory.groups?.firstOrNull { it.id == overlay.groupId }) }
            var read by remember { mutableStateOf(false) }
            val snapshot by core.snapshots.collectAsStateWithLifecycle()
            suspend fun reload() {
                val all = memory.settled { core.appGroups() }
                memory.groups = all
                group = all.firstOrNull { it.id == overlay.groupId }
                read = true
            }
            LaunchedEffect(Unit) { core.snapshots.collect { reload() } }
            fun edited() {
                memory.edited()
                scope.launch { reload() }
            }
            /** Shows the group as [changed], here and in the list behind it. */
            fun show(changed: tv.lounge.core.GroupInfo) {
                group = changed
                memory.groups = memory.groups?.map { if (it.id == changed.id) changed else it }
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
                        group?.let { show(it.copy(name = name.trim())) }
                    },
                    onToggle = { app, add ->
                        val pkg = app.id.removePrefix("app:")
                        edited()
                        core.command(if (add) LayoutCommand.AddToGroup(shown.id, pkg) else LayoutCommand.RemoveFromGroup(shown.id, pkg))
                        group?.let { now -> show(now.copy(apps = if (add) now.apps + pkg else now.apps - pkg)) }
                    },
                    onDelete = {
                        deleting = true
                        edited()
                        memory.groups = memory.groups?.filter { it.id != shown.id }
                        core.command(LayoutCommand.DeleteGroup(shown.id))
                        say(context.getString(R.string.home_screen_group_deleted, shown.name))
                        back(overlay)
                    },
                    firstFocus = first,
                )
            }
        }
        Overlay.Rows -> {
            // Each change is shown at once; a read that began before a later change is thrown away,
            // so it cannot put the older state back on screen.
            suspend fun reload() {
                val (rows, hidden, sources) = memory.settled { Triple(core.homeRows(), core.hiddenItems(), core.continueSources()) }
                memory.rows = rows
                memory.hiddenItems = hidden
                memory.sources = sources
            }
            // A change that alters nothing on screen publishes no snapshot, so the list is also
            // read again a moment after each command has had its turn.
            LaunchedEffect(Unit) { core.snapshots.collect { reload() } }
            fun edited() {
                memory.edited()
                scope.launch { reload() }
            }
            RowsSheet(
                rows = memory.rows,
                hidden = memory.hiddenItems,
                sources = memory.sources,
                onToggle = { row ->
                    val shown = memory.rows?.firstOrNull { it.id == row.id }?.shown ?: row.shown
                    edited()
                    core.command(if (shown) LayoutCommand.HideRow(row.id) else LayoutCommand.ShowRow(row.id))
                    memory.rows = memory.rows?.map { if (it.id == row.id) it.copy(shown = !shown, chosen = true) else it }
                },
                onMove = { row, to ->
                    edited()
                    core.command(LayoutCommand.MoveRow(row.id, to.toUInt()))
                    memory.rows = memory.rows?.let { list ->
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
                    memory.hiddenItems = memory.hiddenItems?.filter { it.id != item.id }
                },
                onToggleSource = { source ->
                    val shown = memory.sources?.firstOrNull { it.id == source.id }?.shown ?: source.shown
                    edited()
                    core.command(if (shown) LayoutCommand.MuteProvider(source.id) else LayoutCommand.UnmuteProvider(source.id))
                    // One that brings nothing is only listed while it is hidden.
                    memory.sources = memory.sources?.filter { it.id != source.id || shown || it.count > 0u }?.map { if (it.id == source.id) it.copy(shown = !shown) else it }
                },
                firstFocus = first,
            )
        }
        Overlay.Plugins -> PluginsSheet(core = core, memory = memory, onOpen = { id -> open(Overlay.PluginDetail(id)) }, firstFocus = first, cameFrom = cameFrom)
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
            memory = memory,
            pluginId = overlay.id,
            // The page of a removed plugin has nothing to go back to.
            onRemoved = { open(Overlay.Plugins); forget(overlay) },
            say = say,
            onPowerSetup = { open(Overlay.PowerSetup) },
            firstFocus = first,
        )
        Overlay.AskAi -> AskSheet(
            core = core,
            memory = memory,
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
            val homesOff by produceState<List<String>?>(null, isDefaultHome) { value = withContext(Dispatchers.IO) { power.homesOff().map { it.label } } }
            val buttonsOn by RemoteButtonKeys.on.collectAsStateWithLifecycle()
            // The home may have been chosen on one of the TV's own screens meanwhile.
            LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { onHomeChanged() }
            HomeRoleSheet(
                isDefaultHome = isDefaultHome,
                packageName = context.packageName,
                powerReady = powerStatus is tv.lounge.power.PowerStatus.Ready,
                takeHome = takeHome,
                homesOff = homesOff,
                onDoItNow = {
                    scope.launch {
                        runCatching { power.finish { power.runAll(takeHome.ifEmpty { listOf(power.homeRole) }) } }
                            .onSuccess { if (!isDefaultHome(context)) say(context.getString(HOME_NOT_TAKEN)) }
                            .onFailure { say((it as? tv.lounge.power.PrivilegedException)?.message ?: context.getString(HOME_NOT_TAKEN)) }
                        onHomeChanged()
                        holds?.check()
                    }
                },
                onPowerSetup = { open(Overlay.PowerSetup) },
                homeButton = HomeButton.standing(uiPrefs.homeButton, uiPrefs.homeButtonSeen, isDefaultHome, buttonsOn),
                onHomeButton = { open(Overlay.RemoteButtons) },
                onRecheck = onHomeChanged,
                say = say,
                firstFocus = first,
                fromHomeButton = cameFrom == Overlay.RemoteButtons,
                fromPowerSetup = cameFrom == Overlay.PowerSetup,
            )
        }
        Overlay.Companion -> CompanionSheet(
            core = core,
            enabled = uiPrefs.companionEnabled,
            onSetEnabled = { on -> scope.launch { prefs.setCompanionEnabled(on) } },
            say = say,
            onPowerSetup = { open(Overlay.PowerSetup) },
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
