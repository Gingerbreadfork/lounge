package tv.lounge.feature.home.settings

import android.content.Intent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.tv.material3.Text
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import tv.lounge.core.Diagnostics
import tv.lounge.design.LoungeIcons
import tv.lounge.design.Language
import tv.lounge.design.LoungeTheme
import tv.lounge.design.R as DesignR
import tv.lounge.design.sounds
import tv.lounge.platform.Prefs
import tv.lounge.feature.home.Overlay
import tv.lounge.feature.home.R
import tv.lounge.feature.home.about.UpdateWord
import tv.lounge.feature.home.about.WhatsNewSettingsRow
import tv.lounge.feature.home.about.shown
import tv.lounge.feature.home.ask.AskSettingsRow
import tv.lounge.feature.home.isDefaultHome
import tv.lounge.feature.home.kids.KidsSettingsRow
import tv.lounge.feature.home.screensaver.ShaderStyle
import tv.lounge.feature.home.screensaver.TvScreensaver
import tv.lounge.feature.home.screensaver.aboutIn
import tv.lounge.feature.home.screensaver.nameIn
import tv.lounge.feature.home.screensaver.words
import tv.lounge.feature.home.sheets.SheetFootnote
import tv.lounge.feature.home.sheets.SheetHeading
import tv.lounge.feature.home.sheets.SheetMemory
import tv.lounge.feature.home.sheets.SheetRow
import tv.lounge.feature.home.sheets.WHOLE
import tv.lounge.feature.home.title
import tv.lounge.feature.home.tv.AccessoryBattery
import tv.lounge.feature.home.tv.NEARBY_DEVICES
import tv.lounge.feature.home.tv.NetworkSettingsRow
import tv.lounge.feature.home.tv.SoundOutput
import tv.lounge.feature.home.tv.accessoryBatteries
import tv.lounge.feature.home.tv.accessoryScreen
import tv.lounge.feature.home.tv.label
import tv.lounge.feature.home.tv.networkSettingsIntent
import tv.lounge.feature.home.tv.soundOutput
import tv.lounge.feature.home.tv.soundSettingsIntent
import tv.lounge.feature.home.tv.tvSettingsIntent

internal fun Boolean?.stepTri(by: Int): Boolean? = when (this) {
    null -> if (by > 0) true else false
    true -> if (by > 0) false else null
    false -> if (by > 0) null else true
}

/** The pages of Settings. Settings itself lists them, with the three places that have a page of their own already. */
enum class SettingsSection { Home, Look, Remote, Access, ThisTv, Lounge }

/**
 * Settings: with no [section], the list of its pages; with one, that page's rows. Values cycle
 * with Left and Right, and a row with more behind it opens its own sheet.
 */
@Composable
internal fun QuickSettingsSheet(
    prefs: Prefs,
    theme: Prefs.Theme,
    /** On, off, or null for the same as the TV. */
    sounds: Boolean?,
    lite: Boolean?,
    reducedMotion: Boolean?,
    showMobileApps: Boolean,
    isDefaultHome: Boolean,
    /** Null until the core has answered, as is each number below. */
    enabledChannels: Int?,
    enabledPlugins: Int?,
    diagnostics: () -> Diagnostics,
    onSetTheme: (Prefs.Theme) -> Unit,
    /** Opens the Sounds sheet. */
    onSounds: () -> Unit,
    /** Opens the Lite mode sheet. */
    onLite: () -> Unit,
    /** Opens the themes the person has made. */
    onOwnThemes: () -> Unit = {},
    onSetReducedMotion: (Boolean?) -> Unit,
    onSetShowMobileApps: (Boolean) -> Unit,
    /** Asks Android for an access through its own dialog. */
    onRequestPermission: (String) -> Unit,
    say: (String) -> Unit,
    onChannels: () -> Unit,
    onRows: () -> Unit,
    /** "All shown" or "2 hidden": what the row editor would say first. */
    rowsSummary: String,
    onGroups: () -> Unit,
    /** "None" or "2 groups". */
    groupsSummary: String,
    /** Where the TV's sound comes out now, as the home already knows it. */
    soundOutput: () -> SoundOutput? = { null },
    /** The page to show, or null for the list of pages. */
    section: SettingsSection? = null,
    onSection: (SettingsSection) -> Unit = {},
    /** The settings kept on this TV, as they are now. */
    ui: Prefs.UiPrefs = Prefs.UiPrefs(),
    /** Opens the list of what the TV may start with. */
    onStartWith: () -> Unit = {},
    /** Whether the TV has TV controls, and so the switch that hides them. */
    hasTvControls: Boolean = false,
    /** Whether the home keeps to apps alone. */
    appsOnly: Boolean? = false,
    onSetAppsOnly: (Boolean) -> Unit = {},
    /** How many recently opened apps follow the pins in Your apps. */
    recentApps: Int?,
    onSetRecentApps: (Int) -> Unit,
    onPlugins: () -> Unit,
    onCompanion: () -> Unit,
    companionOn: Boolean,
    onRecheckHome: () -> Unit,
    onPowerSetup: () -> Unit,
    powerStatus: tv.lounge.power.PowerStatus,
    onAmbient: () -> Unit,
    /** The screensaver the TV starts, as the Screensaver sheet names it, read again on return to Lounge. */
    screensaver: () -> TvScreensaver,
    onSetupAgain: () -> Unit,
    onAbout: () -> Unit,
    onDonate: () -> Unit,
    onUpdates: () -> Unit,
    updateStatus: UpdateWord,
    firstFocus: FocusRequester,
    cameFrom: Overlay? = null,
    backdrop: String = Prefs.STILL_BACKDROP,
    backdrops: List<ShaderStyle>? = emptyList(),
    memory: SheetMemory = remember { SheetMemory() },
    liveBackdrops: Boolean = true,
    flatBackdrops: Boolean = true,
    onSetBackdrop: (String) -> Unit = {},
    notificationsOn: Boolean = true,
    onNotifications: () -> Unit = {},
    /** The tag of the language chosen over the TV's own, or null while Lounge follows the TV. */
    language: String? = null,
    onLanguage: () -> Unit = {},
) {
    val sounds0 = LoungeTheme.sounds
    val scope = rememberCoroutineScope()
    // Back from one of its pages puts focus on the row that opened it.
    val pages = SettingsSection.entries.map { Overlay.SettingsPage(it) } + listOf(
        Overlay.Rows, Overlay.AppGroups(), Overlay.Channels, Overlay.StartWith, Overlay.Plugins, Overlay.NotificationSettings, Overlay.Companion, Overlay.Ambient, Overlay.Lite, Overlay.OwnThemes, Overlay.Sounds,
        Overlay.Language, Overlay.HomeRole, Overlay.PowerSetup, Overlay.Updates, Overlay.Onboarding, Overlay.About, Overlay.Donate, Overlay.RemoteButtons, Overlay.AskAi, Overlay.WhatsNew(), Overlay.Kids, Overlay.Remove,
    )
    // Any release's notes lead back to the one row for What's new.
    val returnTo = (if (cameFrom is Overlay.WhatsNew) Overlay.WhatsNew() else cameFrom)?.takeIf { it in pages }
    fun focusFor(page: Overlay?) = firstFocus.takeIf { page == returnTo }
    fun save(change: suspend Prefs.() -> Unit) {
        sounds0?.tick()
        scope.launch { prefs.change() }
    }

    if (section == null) {
        SettingsList(
            focusFor = ::focusFor,
            onSection = onSection,
            enabledPlugins = enabledPlugins,
            onPlugins = onPlugins,
            notificationsOn = notificationsOn,
            onNotifications = onNotifications,
            companionOn = companionOn,
            onCompanion = onCompanion,
            updateStatus = updateStatus,
            onRequestPermission = onRequestPermission,
            say = say,
            onPowerSetup = onPowerSetup,
        )
        return
    }

    SheetHeading(
        stringResource(
            when (section) {
                SettingsSection.Home -> R.string.sheets_group_home
                SettingsSection.Look -> R.string.sheets_section_look
                SettingsSection.Remote -> R.string.sheets_section_remote
                SettingsSection.Access -> R.string.sheets_group_access
                SettingsSection.ThisTv -> R.string.sheets_group_this_tv
                SettingsSection.Lounge -> R.string.sheets_section_lounge
            },
        ),
    )
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        when (section) {
            SettingsSection.Home -> HomeScreenPage(
                focusFor = ::focusFor,
                save = ::save,
                ui = ui,
                rowsSummary = rowsSummary,
                onRows = onRows,
                groupsSummary = groupsSummary,
                onGroups = onGroups,
                enabledChannels = enabledChannels,
                onChannels = onChannels,
                recentApps = recentApps,
                onSetRecentApps = onSetRecentApps,
                hasTvControls = hasTvControls,
                appsOnly = appsOnly,
                onSetAppsOnly = onSetAppsOnly,
                showMobileApps = showMobileApps,
                onSetShowMobileApps = onSetShowMobileApps,
                onStartWith = onStartWith,
            )
            SettingsSection.Look -> LookPage(
                focusFor = ::focusFor,
                save = ::save,
                ui = ui,
                theme = theme,
                onSetTheme = onSetTheme,
                backdrop = backdrop,
                backdrops = backdrops,
                liveBackdrops = liveBackdrops,
                flatBackdrops = flatBackdrops,
                onSetBackdrop = onSetBackdrop,
                screensaver = screensaver,
                onAmbient = onAmbient,
                lite = lite,
                onLite = onLite,
                onOwnThemes = onOwnThemes,
                reducedMotion = reducedMotion,
                onSetReducedMotion = onSetReducedMotion,
            )
            SettingsSection.Remote -> RemotePage(focusFor = ::focusFor, save = ::save, ui = ui, sounds = sounds, onSounds = onSounds, say = say, memory = memory)
            SettingsSection.Access -> AccessPage(
                focusFor = ::focusFor,
                isDefaultHome = isDefaultHome,
                powerStatus = powerStatus,
                onRecheckHome = onRecheckHome,
                onPowerSetup = onPowerSetup,
                onRequestPermission = onRequestPermission,
                say = say,
            )
            SettingsSection.ThisTv -> ThisTvPage(focusFor = ::focusFor, language = language, onLanguage = onLanguage, soundOutput = soundOutput)
            SettingsSection.Lounge -> LoungePage(
                focusFor = ::focusFor,
                updateStatus = updateStatus,
                onUpdates = onUpdates,
                onAbout = onAbout,
                onDonate = onDonate,
                onSetupAgain = onSetupAgain,
                diagnostics = diagnostics,
            )
        }
    }
    // Only these pages have rows that Left and Right change.
    if (section != null && section <= SettingsSection.Remote) SheetFootnote(stringResource(R.string.sheets_footnote))
}

/** The list Settings opens on: its pages, with the places that have a sheet of their own between them. */
@Composable
private fun SettingsList(
    focusFor: (Overlay?) -> FocusRequester?,
    onSection: (SettingsSection) -> Unit,
    enabledPlugins: Int?,
    onPlugins: () -> Unit,
    notificationsOn: Boolean,
    onNotifications: () -> Unit,
    companionOn: Boolean,
    onCompanion: () -> Unit,
    updateStatus: UpdateWord,
    onRequestPermission: (String) -> Unit,
    say: (String) -> Unit,
    onPowerSetup: () -> Unit,
) {
    val colors = LoungeTheme.colors
    val on = stringResource(DesignR.string.common_on)
    val off = stringResource(DesignR.string.common_off)
    val access = rememberAccessAsker(onRequestPermission, say, onPowerSetup)
    SheetHeading(stringResource(DesignR.string.common_settings))
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        @Composable
        fun page(to: SettingsSection, icon: ImageVector, title: Int, about: Int, value: String? = null, accent: Color = colors.dust, first: Boolean = false) = SheetRow(
            icon = icon,
            title = stringResource(title),
            subtitle = stringResource(about),
            subtitleLines = WHOLE,
            value = value,
            accent = accent,
            onClick = { onSection(to) },
            focusRequester = focusFor(Overlay.SettingsPage(to)) ?: if (first) focusFor(null) else null,
        )
        page(SettingsSection.Home, SettingsGlyphs.Home, R.string.sheets_group_home, R.string.sheets_section_home_about, first = true)
        KidsSettingsRow(focusFor(Overlay.Kids))
        page(SettingsSection.Look, LoungeIcons.Theme, R.string.sheets_section_look, R.string.sheets_section_look_about)
        page(SettingsSection.Remote, LoungeIcons.Controller, R.string.sheets_section_remote, R.string.sheets_section_remote_about)
        SheetRow(
            icon = SettingsGlyphs.Plugin,
            title = stringResource(R.string.sheets_plugins_title),
            subtitle = stringResource(R.string.sheets_plugins_subtitle),
            subtitleLines = WHOLE,
            value = enabledPlugins?.let { if (it == 0) stringResource(R.string.sheets_plugins_none_on) else pluralStringResource(R.plurals.sheets_plugins_on, it, it) },
            onClick = onPlugins,
            focusRequester = focusFor(Overlay.Plugins),
        )
        val notificationsAllowed = access.isOn(Access.NowPlaying)
        SheetRow(
            icon = LoungeIcons.Bell,
            title = stringResource(DesignR.string.common_notifications),
            subtitle = stringResource(R.string.sheets_notifications_subtitle),
            subtitleLines = WHOLE,
            value = if (!notificationsAllowed) stringResource(R.string.sheets_not_allowed) else if (notificationsOn) on else off,
            accent = if (notificationsAllowed && notificationsOn) colors.signal else colors.dust,
            onClick = onNotifications,
            focusRequester = focusFor(Overlay.NotificationSettings),
        )
        SheetRow(
            icon = LoungeIcons.Phone,
            title = stringResource(DesignR.string.common_phone_companion),
            subtitle = stringResource(R.string.sheets_companion_row_subtitle),
            subtitleLines = WHOLE,
            value = if (companionOn) on else off,
            accent = if (companionOn) colors.signal else colors.dust,
            onClick = onCompanion,
            focusRequester = focusFor(Overlay.Companion),
        )
        AskSettingsRow(focusFor(Overlay.AskAi))
        page(SettingsSection.Access, LoungeIcons.Show, R.string.sheets_group_access, R.string.sheets_section_access_about)
        page(SettingsSection.ThisTv, LoungeIcons.Tv, R.string.sheets_group_this_tv, R.string.sheets_section_this_tv_about)
        page(
            SettingsSection.Lounge,
            SettingsGlyphs.Sofa,
            R.string.sheets_section_lounge,
            R.string.sheets_section_lounge_about,
            // A new version waiting is said here, so it is seen without opening the page.
            value = updateStatus.shown().takeIf { updateStatus.text == R.string.updates_word_available || updateStatus.text == R.string.updates_word_ready || updateStatus.text == R.string.updates_word_problem },
            accent = if (updateStatus.text == R.string.updates_word_problem) colors.ember else colors.houselight,
        )
        WhatsNewSettingsRow(focusFor(Overlay.WhatsNew()))
    }
}

/** The rows of the Home screen page. */
@Composable
private fun HomeScreenPage(
    focusFor: (Overlay?) -> FocusRequester?,
    save: (suspend Prefs.() -> Unit) -> Unit,
    ui: Prefs.UiPrefs,
    rowsSummary: String,
    onRows: () -> Unit,
    groupsSummary: String,
    onGroups: () -> Unit,
    enabledChannels: Int?,
    onChannels: () -> Unit,
    recentApps: Int?,
    onSetRecentApps: (Int) -> Unit,
    hasTvControls: Boolean,
    appsOnly: Boolean?,
    onSetAppsOnly: (Boolean) -> Unit,
    showMobileApps: Boolean,
    onSetShowMobileApps: (Boolean) -> Unit,
    onStartWith: () -> Unit,
) {
    val colors = LoungeTheme.colors
    val sounds0 = LoungeTheme.sounds
    val on = stringResource(DesignR.string.common_on)
    val off = stringResource(DesignR.string.common_off)
    SheetRow(
        icon = LoungeIcons.Rows,
        title = stringResource(R.string.sheets_rows_title),
        subtitle = stringResource(R.string.sheets_rows_subtitle),
        value = rowsSummary,
        onClick = onRows,
        focusRequester = focusFor(Overlay.Rows) ?: focusFor(null),
    )
    SheetRow(
        icon = LoungeIcons.Apps,
        title = stringResource(R.string.groups_title),
        subtitle = stringResource(R.string.sheets_groups_subtitle),
        value = groupsSummary,
        onClick = onGroups,
        focusRequester = focusFor(Overlay.AppGroups()),
    )
    SheetRow(
        icon = LoungeIcons.Guide,
        title = stringResource(R.string.sheets_channels_title),
        subtitle = stringResource(R.string.sheets_channels_subtitle),
        value = enabledChannels?.let { if (it == 0) stringResource(R.string.sheets_channels_none) else pluralStringResource(R.plurals.sheets_channels_on, it, it) },
        onClick = onChannels,
        focusRequester = focusFor(Overlay.Channels),
    )
    val steps = listOf(0, 5, 10, 15)
    /** Steps from the number in use, or does nothing until it is known. */
    fun stepApps(by: Int) {
        if (recentApps == null) return
        val at = steps.indexOf(recentApps).let { if (it < 0) 1 else it }
        sounds0?.tick()
        onSetRecentApps(steps[(at + by).mod(steps.size)])
    }
    SheetRow(
        icon = LoungeIcons.Apps,
        title = stringResource(R.string.sheets_your_apps_title),
        subtitle = stringResource(R.string.sheets_your_apps_subtitle),
        value = recentApps?.let { if (it == 0) stringResource(R.string.sheets_your_apps_pinned_only) else pluralStringResource(R.plurals.sheets_your_apps_recent, it, it) },
        onClick = { stepApps(1) },
        onCycle = ::stepApps,
    )
    SheetRow(
        icon = LoungeIcons.Frame,
        title = stringResource(R.string.sheets_stage_title),
        subtitle = stringResource(R.string.sheets_stage_subtitle),
        subtitleLines = WHOLE,
        value = if (ui.showStage) on else off,
        accent = if (ui.showStage) colors.signal else colors.dust,
        onClick = { save { setShowStage(!ui.showStage) } },
        onCycle = { save { setShowStage(!ui.showStage) } },
    )
    if (hasTvControls) {
        SheetRow(
            icon = LoungeIcons.Tv,
            title = stringResource(DesignR.string.common_tv_controls),
            subtitle = stringResource(R.string.sheets_tv_controls_subtitle),
            subtitleLines = WHOLE,
            value = if (ui.showTvControls) on else off,
            accent = if (ui.showTvControls) colors.signal else colors.dust,
            onClick = { save { setShowTvControls(!ui.showTvControls) } },
            onCycle = { save { setShowTvControls(!ui.showTvControls) } },
        )
    }
    SheetRow(
        icon = LoungeIcons.Apps,
        title = stringResource(R.string.sheets_apps_only_title),
        subtitle = stringResource(R.string.sheets_apps_only_subtitle),
        // Nothing is said, and a press does nothing, until the core has answered.
        value = appsOnly?.let { if (it) on else off }.orEmpty(),
        accent = if (appsOnly == true) colors.signal else colors.dust,
        onClick = { appsOnly?.let { sounds0?.tick(); onSetAppsOnly(!it) } },
        onCycle = { appsOnly?.let { sounds0?.tick(); onSetAppsOnly(!it) } },
    )
    SheetRow(
        icon = SettingsGlyphs.PhoneApps,
        title = stringResource(R.string.sheets_phone_apps_title),
        subtitle = stringResource(R.string.sheets_phone_apps_subtitle),
        value = if (showMobileApps) on else off,
        accent = if (showMobileApps) colors.signal else colors.dust,
        onClick = { sounds0?.tick(); onSetShowMobileApps(!showMobileApps) },
        onCycle = { sounds0?.tick(); onSetShowMobileApps(!showMobileApps) },
    )
    SheetRow(
        icon = LoungeIcons.Power,
        title = stringResource(R.string.sheets_start_title),
        subtitle = stringResource(R.string.sheets_start_subtitle),
        subtitleLines = WHOLE,
        value = ui.startTitle?.takeIf { ui.startAction != null } ?: stringResource(R.string.sheets_start_home),
        onClick = onStartWith,
        focusRequester = focusFor(Overlay.StartWith),
    )
}

/** The rows of the Look page. */
@Composable
private fun LookPage(
    focusFor: (Overlay?) -> FocusRequester?,
    save: (suspend Prefs.() -> Unit) -> Unit,
    ui: Prefs.UiPrefs,
    theme: Prefs.Theme,
    onSetTheme: (Prefs.Theme) -> Unit,
    backdrop: String,
    /** Null until read. */
    backdrops: List<ShaderStyle>?,
    liveBackdrops: Boolean,
    flatBackdrops: Boolean,
    onSetBackdrop: (String) -> Unit,
    screensaver: () -> TvScreensaver,
    onAmbient: () -> Unit,
    lite: Boolean?,
    onLite: () -> Unit,
    onOwnThemes: () -> Unit,
    reducedMotion: Boolean?,
    onSetReducedMotion: (Boolean?) -> Unit,
) {
    val colors = LoungeTheme.colors
    val sounds0 = LoungeTheme.sounds
    val resources = LocalResources.current
    val on = stringResource(DesignR.string.common_on)
    val off = stringResource(DesignR.string.common_off)
    var saver by remember { mutableStateOf(screensaver()) }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { saver = screensaver() }
    // The built-in themes in their order, then the person's own in theirs.
    fun stepTheme(by: Int) {
        val rooms = Prefs.Theme.entries
        val at = ui.ownTheme?.let { rooms.size + ui.ownThemes.indexOf(it) } ?: rooms.indexOf(theme)
        val next = (at + by).mod(rooms.size + ui.ownThemes.size)
        if (next < rooms.size) {
            sounds0?.tick()
            onSetTheme(rooms[next])
        } else {
            save { useOwnTheme(ui.ownThemes[next - rooms.size].id) }
        }
    }
    SheetRow(
        icon = LoungeIcons.Theme,
        title = stringResource(R.string.sheets_theme_title),
        subtitle = stringResource(R.string.sheets_theme_subtitle),
        subtitleLines = WHOLE,
        value = ui.ownTheme?.name ?: stringResource(theme.title),
        onClick = { stepTheme(1) },
        onCycle = ::stepTheme,
        focusRequester = focusFor(null),
    )
    SheetRow(
        icon = SettingsGlyphs.OwnThemes,
        title = stringResource(R.string.own_themes_title),
        subtitle = stringResource(R.string.own_themes_subtitle),
        subtitleLines = WHOLE,
        value = if (ui.ownThemes.isEmpty()) stringResource(R.string.own_themes_none) else pluralStringResource(R.plurals.own_themes_count, ui.ownThemes.size, ui.ownThemes.size),
        onClick = { sounds0?.tick(); onOwnThemes() },
        focusRequester = focusFor(Overlay.OwnThemes),
    )
    val scenes = listOf(Triple(Prefs.STILL_BACKDROP, stringResource(R.string.sheets_background_still), stringResource(R.string.sheets_background_still_about))) +
        backdrops.orEmpty().map { Triple(it.id, it.nameIn(resources), it.aboutIn(resources)) }
    val sceneAt = scenes.indexOfFirst { it.first == backdrop }.coerceAtLeast(0)
    val sceneKnown = backdrops != null || backdrop == Prefs.STILL_BACKDROP
    /** Steps to another background once there are any to step to. */
    fun stepScene(by: Int) {
        if (backdrops == null) return
        sounds0?.tick()
        onSetBackdrop(scenes[(sceneAt + by).mod(scenes.size)].first)
    }
    SheetRow(
        icon = SettingsGlyphs.Scene,
        title = stringResource(R.string.sheets_background_title),
        value = scenes[sceneAt].second.takeIf { sceneKnown },
        subtitle = when {
            !sceneKnown -> null
            sceneAt > 0 && !(if (backdrops.orEmpty()[sceneAt - 1].flat) flatBackdrops else liveBackdrops) -> stringResource(R.string.sheets_background_still_for_now)
            else -> scenes[sceneAt].third
        },
        onClick = { stepScene(1) },
        onCycle = ::stepScene,
    )
    val textSizes = Prefs.TextSize.entries
    SheetRow(
        icon = LoungeIcons.Text,
        title = stringResource(R.string.sheets_text_size_title),
        subtitle = stringResource(R.string.sheets_text_size_subtitle),
        subtitleLines = WHOLE,
        value = stringResource(
            when (ui.textSize) {
                Prefs.TextSize.Normal -> R.string.sheets_size_normal
                Prefs.TextSize.Large -> R.string.sheets_size_large
                Prefs.TextSize.Largest -> R.string.sheets_size_largest
            },
        ),
        onClick = { save { setTextSize(textSizes[(ui.textSize.ordinal + 1).mod(textSizes.size)]) } },
        onCycle = { by -> save { setTextSize(textSizes[(ui.textSize.ordinal + by).mod(textSizes.size)]) } },
    )
    SheetRow(
        icon = LoungeIcons.Size,
        title = stringResource(R.string.sheets_tile_size_title),
        subtitle = stringResource(R.string.sheets_tile_size_subtitle),
        subtitleLines = WHOLE,
        value = stringResource(if (ui.largeTiles) R.string.sheets_size_large else R.string.sheets_size_normal),
        onClick = { save { setLargeTiles(!ui.largeTiles) } },
        onCycle = { save { setLargeTiles(!ui.largeTiles) } },
    )
    SheetRow(
        icon = SettingsGlyphs.Clock,
        title = stringResource(R.string.sheets_clock_title),
        subtitle = stringResource(R.string.sheets_clock_subtitle),
        subtitleLines = WHOLE,
        value = if (ui.showClock) on else off,
        accent = if (ui.showClock) colors.signal else colors.dust,
        onClick = { save { setShowClock(!ui.showClock) } },
        onCycle = { save { setShowClock(!ui.showClock) } },
    )
    SheetRow(
        icon = SettingsGlyphs.Sofa,
        title = stringResource(R.string.sheets_holiday_title),
        subtitle = stringResource(if (ui.holidayMarks) R.string.sheets_holiday_subtitle else R.string.sheets_holiday_off_subtitle),
        subtitleLines = WHOLE,
        value = if (ui.holidayMarks) on else off,
        accent = if (ui.holidayMarks) colors.signal else colors.dust,
        onClick = { save { setHolidayMarks(!ui.holidayMarks) } },
        onCycle = { save { setHolidayMarks(!ui.holidayMarks) } },
    )
    SheetRow(
        icon = LoungeIcons.Frame,
        title = stringResource(DesignR.string.common_screensaver),
        subtitle = stringResource(R.string.sheets_screensaver_subtitle),
        subtitleLines = WHOLE,
        value = saver.words(),
        accent = if (saver == TvScreensaver.Lounge) colors.signal else colors.dust,
        onClick = onAmbient,
        focusRequester = focusFor(Overlay.Ambient),
    )
    SheetRow(
        icon = SettingsGlyphs.Gauge,
        title = stringResource(R.string.sheets_lite_title),
        subtitle = stringResource(liteLine(lite, LoungeTheme.visuals.lite)),
        subtitleLines = WHOLE,
        value = when (lite) { null -> stringResource(R.string.sheets_automatic); true -> on; false -> off },
        onClick = onLite,
        focusRequester = focusFor(Overlay.Lite),
    )
    SheetRow(
        icon = LoungeIcons.Move,
        title = stringResource(R.string.sheets_reduce_motion_title),
        subtitle = stringResource(R.string.sheets_reduce_motion_subtitle),
        subtitleLines = WHOLE,
        value = when (reducedMotion) { null -> stringResource(R.string.sheets_follow_system); true -> on; false -> off },
        onClick = { sounds0?.tick(); onSetReducedMotion(reducedMotion.stepTri(1)) },
        onCycle = { by -> sounds0?.tick(); onSetReducedMotion(reducedMotion.stepTri(by)) },
    )
}

/** The rows of the Remote and sounds page. */
@Composable
private fun RemotePage(
    focusFor: (Overlay?) -> FocusRequester?,
    save: (suspend Prefs.() -> Unit) -> Unit,
    ui: Prefs.UiPrefs,
    /** On, off, or null for the same as the TV. */
    sounds: Boolean?,
    onSounds: () -> Unit,
    say: (String) -> Unit,
    memory: SheetMemory,
) {
    val colors = LoungeTheme.colors
    val tvSounds = tvSoundsOn()
    val resources = LocalResources.current
    val on = stringResource(DesignR.string.common_on)
    val off = stringResource(DesignR.string.common_off)
    val context = LocalContext.current
    var accessories by remember { mutableStateOf(accessoryScreen(context)) }
    // What each paired device says of its battery, read again on coming back and once Nearby devices is allowed.
    var batteriesRead by remember { mutableIntStateOf(0) }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { batteriesRead++ }
    LaunchedEffect(batteriesRead) { memory.batteries = withContext(Dispatchers.IO) { accessoryBatteries(context) } }
    val batteries = memory.batteries.orEmpty()
    val accessoryScope = rememberCoroutineScope()
    var leavingForSettings by remember { mutableStateOf<kotlinx.coroutines.Job?>(null) }
    // Says what to look for and leaves it on screen a moment, since the TV's settings cover it.
    fun findInTvSettings(settings: Intent?) {
        if (settings == null || leavingForSettings != null) return
        say(resources.getString(R.string.sheets_accessories_in_settings))
        leavingForSettings = accessoryScope.launch {
            delay(2_000)
            leavingForSettings = null
            runCatching { context.startActivity(settings) }
        }
    }
    // Another screen opened in the meantime takes its place.
    LifecycleEventEffect(Lifecycle.Event.ON_PAUSE) {
        leavingForSettings?.cancel()
        leavingForSettings = null
    }
    // Asked on the row's press where the TV wants it. Refused, the TV's settings open instead.
    val askNearby = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        val now = accessoryScreen(context)
        accessories = now
        batteriesRead++
        val screen = now?.open.takeIf { granted }
        if (screen != null) runCatching { context.startActivity(screen) } else findInTvSettings(now?.settings)
    }
    val holdTimes = Prefs.HoldTime.entries
    SheetRow(
        icon = SettingsGlyphs.Clock,
        title = stringResource(R.string.sheets_hold_time_title),
        subtitle = stringResource(R.string.sheets_hold_time_subtitle),
        subtitleLines = WHOLE,
        value = stringResource(
            when (ui.holdTime) {
                Prefs.HoldTime.Short -> R.string.sheets_hold_time_short
                Prefs.HoldTime.Normal -> R.string.sheets_hold_time_normal
                Prefs.HoldTime.Long -> R.string.sheets_hold_time_long
            },
        ),
        onClick = { save { setHoldTime(holdTimes[(ui.holdTime.ordinal + 1).mod(holdTimes.size)]) } },
        onCycle = { by -> save { setHoldTime(holdTimes[(ui.holdTime.ordinal + by).mod(holdTimes.size)]) } },
        focusRequester = focusFor(null),
    )
    SheetRow(
        icon = LoungeIcons.Info,
        title = stringResource(R.string.sheets_hold_hint_title),
        subtitle = stringResource(R.string.sheets_hold_hint_subtitle),
        subtitleLines = WHOLE,
        value = if (ui.holdHints) on else off,
        accent = if (ui.holdHints) colors.signal else colors.dust,
        onClick = { save { setHoldHints(!ui.holdHints) } },
        onCycle = { save { setHoldHints(!ui.holdHints) } },
    )
    RemoteButtonsRow(ui.remoteButtons.size, focusFor(Overlay.RemoteButtons))
    accessories?.let { screen ->
        SheetRow(
            icon = LoungeIcons.Bluetooth,
            title = stringResource(R.string.sheets_accessories_title),
            subtitle = stringResource(if (screen.open == null && screen.locked != null) R.string.sheets_accessories_subtitle_ask else R.string.sheets_accessories_subtitle),
            lines = if (batteries.isEmpty()) {
                null
            } else {
                {
                    batteries.forEach { battery ->
                        Text(
                            stringResource(R.string.sheets_accessories_battery, battery.name, stringResource(R.string.updates_percent, battery.percent)),
                            style = LoungeTheme.typography.caption,
                            color = if (battery.low) colors.ember else colors.dust,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            },
            onClick = {
                when {
                    screen.open != null -> runCatching { context.startActivity(screen.open) }
                    screen.locked != null -> askNearby.launch(NEARBY_DEVICES)
                    else -> findInTvSettings(screen.settings)
                }
            },
        )
    }
    SheetRow(
        icon = LoungeIcons.Volume,
        title = stringResource(R.string.sheets_sounds_title),
        subtitle = stringResource(R.string.sheets_sounds_subtitle),
        subtitleLines = WHOLE,
        value = stringResource(soundsWord(sounds)),
        accent = if (sounds ?: tvSounds) colors.signal else colors.dust,
        onClick = onSounds,
        focusRequester = focusFor(Overlay.Sounds),
    )
}

/** The rows of the Access page: what Android lets Lounge read, then what Lounge holds on this TV. */
@Composable
private fun AccessPage(
    focusFor: (Overlay?) -> FocusRequester?,
    isDefaultHome: Boolean,
    powerStatus: tv.lounge.power.PowerStatus,
    onRecheckHome: () -> Unit,
    onPowerSetup: () -> Unit,
    onRequestPermission: (String) -> Unit,
    say: (String) -> Unit,
) {
    val access = rememberAccessAsker(onRequestPermission, say, onPowerSetup)
    Access.asked.forEachIndexed { i, a -> AccessRow(a, access, focusFor(null).takeIf { i == 0 }) }
    HoldRows(
        isDefaultHome = isDefaultHome,
        powerStatus = powerStatus,
        onRecheckHome = onRecheckHome,
        onPowerSetup = onPowerSetup,
        say = say,
        homeFocus = focusFor(Overlay.HomeRole),
        buttonsFocus = focusFor(Overlay.RemoteButtons),
        powerFocus = focusFor(Overlay.PowerSetup),
    )
}

/** The rows of the This TV page. Those that hand over to the TV's own settings show only on a TV with a screen for them. */
@Composable
private fun ThisTvPage(focusFor: (Overlay?) -> FocusRequester?, language: String?, onLanguage: () -> Unit, soundOutput: () -> SoundOutput?) {
    val resources = LocalResources.current
    val context = LocalContext.current
    val tvSettings = remember { tvSettingsIntent(context) }
    val networkSettings = remember { networkSettingsIntent(context) }
    val soundSettings = remember { soundSettingsIntent(context) }
    SheetRow(
        icon = SettingsGlyphs.Language,
        title = stringResource(R.string.sheets_language_title),
        subtitle = stringResource(R.string.sheets_language_subtitle),
        subtitleLines = WHOLE,
        value = Language.shipped.firstOrNull { it.tag == language }?.name ?: stringResource(R.string.sheets_language_same_as_tv),
        onClick = onLanguage,
        focusRequester = focusFor(Overlay.Language) ?: focusFor(null),
    )
    networkSettings?.let { screen -> NetworkSettingsRow(screen) }
    soundSettings?.let { screen ->
        SheetRow(
            icon = LoungeIcons.Soundbar,
            title = stringResource(R.string.sheets_sound_title),
            subtitle = stringResource(R.string.sheets_sound_subtitle),
            value = soundOutput()?.label(resources),
            onClick = { runCatching { context.startActivity(screen) } },
        )
    }
    tvSettings?.let { screen ->
        SheetRow(
            icon = SettingsGlyphs.Cog,
            title = stringResource(R.string.sheets_tv_settings_title),
            subtitle = stringResource(R.string.sheets_tv_settings_subtitle),
            onClick = { runCatching { context.startActivity(screen) } },
        )
    }
    RestartTvRow(focusFor(Overlay.PowerSetup))
}

/** The rows of the About and updates page. */
@Composable
private fun LoungePage(
    focusFor: (Overlay?) -> FocusRequester?,
    updateStatus: UpdateWord,
    onUpdates: () -> Unit,
    onAbout: () -> Unit,
    onDonate: () -> Unit,
    onSetupAgain: () -> Unit,
    diagnostics: () -> Diagnostics,
) {
    val colors = LoungeTheme.colors
    var showDiagnostics by remember { mutableStateOf(false) }
    var diag by remember { mutableStateOf<Diagnostics?>(null) }
    LaunchedEffect(showDiagnostics) {
        diag = if (showDiagnostics) withContext(Dispatchers.IO) { diagnostics() } else null
    }
    SheetRow(
        icon = SettingsGlyphs.Download,
        title = stringResource(R.string.sheets_updates_title),
        subtitle = stringResource(R.string.sheets_updates_subtitle),
        subtitleLines = WHOLE,
        value = updateStatus.shown(),
        accent = when (updateStatus.text) {
            R.string.updates_word_up_to_date -> colors.signal
            R.string.updates_word_problem -> colors.ember
            R.string.updates_word_available, R.string.updates_word_ready -> colors.houselight
            else -> colors.dust
        },
        onClick = onUpdates,
        focusRequester = focusFor(Overlay.Updates) ?: focusFor(null),
    )
    SheetRow(icon = SettingsGlyphs.Sofa, title = stringResource(R.string.sheets_about_title), subtitle = stringResource(R.string.sheets_about_subtitle), onClick = onAbout, focusRequester = focusFor(Overlay.About))
    SheetRow(icon = SettingsGlyphs.Heart, title = stringResource(R.string.sheets_support_title), subtitle = stringResource(R.string.sheets_support_subtitle), onClick = onDonate, focusRequester = focusFor(Overlay.Donate))
    SheetRow(
        icon = LoungeIcons.Refresh,
        title = stringResource(R.string.sheets_setup_again),
        subtitle = stringResource(R.string.sheets_setup_again_subtitle),
        subtitleLines = WHOLE,
        onClick = onSetupAgain,
        focusRequester = focusFor(Overlay.Onboarding),
    )
    SheetRow(
        icon = LoungeIcons.Info,
        title = stringResource(R.string.sheets_diagnostics_title),
        subtitle = stringResource(R.string.sheets_diagnostics_subtitle),
        value = stringResource(if (showDiagnostics) DesignR.string.common_hide else DesignR.string.common_show),
        onClick = { showDiagnostics = !showDiagnostics },
    )
    if (showDiagnostics) {
        diag?.let { d ->
            Column(Modifier.padding(start = 20.dp, top = 4.dp, bottom = 8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                DiagLine(stringResource(R.string.sheets_diagnostics_items), d.items.toString())
                DiagLine(stringResource(R.string.sheets_diagnostics_revision), d.revision.toString())
                DiagLine(stringResource(R.string.sheets_diagnostics_requests), d.ffiCalls.toString())
                DiagLine(stringResource(R.string.sheets_diagnostics_rebuild), stringResource(R.string.sheets_diagnostics_ms, (d.lastBuildMicros / 1000u).toString()))
                DiagLine(stringResource(R.string.sheets_diagnostics_saved), stringResource(R.string.sheets_diagnostics_kb, (d.dbBytes / 1024u).toString()))
                DiagLine(stringResource(R.string.sheets_diagnostics_waiting), d.queueDepth.toString())
            }
        }
    }
    RestartLoungeRow()
    RemoveSettingsRow(focusFor(Overlay.Remove))
}

@Composable
private fun DiagLine(label: String, value: String) {
    val colors = LoungeTheme.colors
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
        Text(label, style = LoungeTheme.typography.caption, color = colors.dust)
        Text(value, style = LoungeTheme.typography.caption, color = colors.limelight)
    }
}
