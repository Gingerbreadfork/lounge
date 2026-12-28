package tv.lounge.feature.home.settings

import android.content.res.Resources
import android.view.KeyEvent
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import tv.lounge.core.HomeSnapshot
import tv.lounge.core.Tile
import tv.lounge.design.Hairline
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.R as DesignR
import tv.lounge.design.sounds
import tv.lounge.platform.ButtonPressesState
import tv.lounge.platform.HomeButton
import tv.lounge.platform.Holds
import tv.lounge.platform.Lost
import tv.lounge.platform.Repair
import tv.lounge.platform.HomeStanding
import tv.lounge.platform.HomeTrial
import tv.lounge.platform.RemoteButton
import tv.lounge.platform.RemoteButtonKeys
import tv.lounge.platform.RemoteButtons
import tv.lounge.platform.RemoteKey
import tv.lounge.feature.home.R
import tv.lounge.feature.home.isDefaultHome
import tv.lounge.feature.home.notifications.AppIcon
import tv.lounge.feature.home.search.heard
import tv.lounge.feature.home.sheets.SheetFootnote
import tv.lounge.feature.home.sheets.SheetGroup
import tv.lounge.feature.home.sheets.SheetHeading
import tv.lounge.feature.home.sheets.SheetRow
import tv.lounge.feature.home.sheets.WHOLE
import tv.lounge.feature.home.title
import tv.lounge.feature.home.tv.inputsOf

/** The buttons Android names, by the word a remote prints on them. */
private val NAMES = mapOf(
    KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE to R.string.remote_buttons_name_play_pause,
    KeyEvent.KEYCODE_MEDIA_PLAY to R.string.remote_buttons_name_play,
    KeyEvent.KEYCODE_MEDIA_PAUSE to R.string.remote_buttons_name_pause,
    KeyEvent.KEYCODE_MEDIA_STOP to R.string.remote_buttons_name_stop,
    KeyEvent.KEYCODE_MEDIA_NEXT to R.string.remote_buttons_name_next,
    KeyEvent.KEYCODE_MEDIA_PREVIOUS to R.string.remote_buttons_name_previous,
    KeyEvent.KEYCODE_MEDIA_REWIND to R.string.remote_buttons_name_rewind,
    KeyEvent.KEYCODE_MEDIA_FAST_FORWARD to R.string.remote_buttons_name_fast_forward,
    KeyEvent.KEYCODE_MEDIA_RECORD to R.string.remote_buttons_name_record,
    KeyEvent.KEYCODE_PROG_RED to R.string.remote_buttons_name_red,
    KeyEvent.KEYCODE_PROG_GREEN to R.string.remote_buttons_name_green,
    KeyEvent.KEYCODE_PROG_YELLOW to R.string.remote_buttons_name_yellow,
    KeyEvent.KEYCODE_PROG_BLUE to R.string.remote_buttons_name_blue,
    KeyEvent.KEYCODE_GUIDE to R.string.remote_buttons_name_guide,
    KeyEvent.KEYCODE_INFO to R.string.remote_buttons_name_info,
    KeyEvent.KEYCODE_MENU to R.string.remote_buttons_name_menu,
    KeyEvent.KEYCODE_SETTINGS to R.string.remote_buttons_name_settings,
    KeyEvent.KEYCODE_TV_INPUT to R.string.remote_buttons_name_input,
    KeyEvent.KEYCODE_CHANNEL_UP to R.string.remote_buttons_name_channel_up,
    KeyEvent.KEYCODE_CHANNEL_DOWN to R.string.remote_buttons_name_channel_down,
    KeyEvent.KEYCODE_SEARCH to R.string.remote_buttons_name_search,
    KeyEvent.KEYCODE_ASSIST to R.string.remote_buttons_name_assistant,
    KeyEvent.KEYCODE_VOICE_ASSIST to R.string.remote_buttons_name_assistant,
    KeyEvent.KEYCODE_CAPTIONS to R.string.remote_buttons_name_subtitles,
)

/** The first and last of Android's numbered app buttons, which it added after the oldest TV Lounge runs on. */
private const val APP_BUTTON_1 = 297
private const val APP_BUTTON_4 = 300

/**
 * What a remote button is called on screen: the word printed on it where Android knows the
 * button, and otherwise a number that tells it from the others.
 */
internal fun buttonName(resources: Resources, key: RemoteKey): String {
    val code = key.keyCode
    NAMES[code]?.let { return resources.getString(it) }
    return when (code) {
        in KeyEvent.KEYCODE_0..KeyEvent.KEYCODE_9 -> (code - KeyEvent.KEYCODE_0).toString()
        in KeyEvent.KEYCODE_F1..KeyEvent.KEYCODE_F12 -> "F${code - KeyEvent.KEYCODE_F1 + 1}"
        in KeyEvent.KEYCODE_BUTTON_1..KeyEvent.KEYCODE_BUTTON_16 -> resources.getString(R.string.remote_buttons_name_number, code - KeyEvent.KEYCODE_BUTTON_1 + 1)
        in APP_BUTTON_1..APP_BUTTON_4 -> resources.getString(R.string.remote_buttons_name_app, code - APP_BUTTON_1 + 1)
        KeyEvent.KEYCODE_UNKNOWN -> resources.getString(R.string.remote_buttons_name_number, key.scanCode)
        else -> resources.getString(R.string.remote_buttons_name_number, code)
    }
}

/** The app or input [action] opens, as the home has it now, or null for one the TV no longer has. */
private fun tileFor(snapshot: HomeSnapshot, action: String): Tile? =
    snapshot.allApps.firstOrNull { it.action == action } ?: inputsOf(snapshot).firstOrNull { it.action == action }

/**
 * Hands each button pressed to [heard] while this is on screen with Lounge in front. Until it
 * leaves, a button with a new job is told here and does not do it.
 */
@Composable
private fun HearButtons(heard: (RemoteKey) -> Unit) {
    val heardNow = rememberUpdatedState(heard)
    LifecycleResumeEffect(Unit) {
        val listener: (RemoteKey) -> Unit = { heardNow.value(it) }
        RemoteButtonKeys.listen(listener)
        onPauseOrDispose { RemoteButtonKeys.stopListening(listener) }
    }
}

/**
 * A lamp behind the remote glyph that breathes while Lounge waits for a button, as the one
 * behind the microphone does while it listens. Reduced motion holds it still.
 */
@Composable
private fun WaitingLamp() {
    val colors = LoungeTheme.colors
    val still = LoungeTheme.motion.reducedMotion
    val breath = if (still) {
        null
    } else {
        rememberInfiniteTransition(label = "waiting").animateFloat(0f, 1f, infiniteRepeatable(tween(1_600), RepeatMode.Reverse), label = "breath")
    }
    // Drawn past its own edge, so its words line up with those of the rows under it.
    Box(
        Modifier.size(28.dp).drawBehind {
            val swell = breath?.value ?: 0.5f
            val lamp = 23.dp.toPx()
            drawCircle(colors.houselight.copy(alpha = 0.08f + 0.10f * swell), radius = lamp * (0.80f + 0.20f * swell))
            drawCircle(colors.houselight.copy(alpha = 0.20f), radius = lamp * 0.66f)
        },
        contentAlignment = Alignment.Center,
    ) {
        androidx.tv.material3.Icon(SettingsGlyphs.Remote, contentDescription = null, tint = colors.houselight, modifier = Modifier.size(24.dp))
    }
}

/** Opens Remote buttons from its row in Settings. Whatever shows Settings provides it. */
internal val LocalOpenRemoteButtons = staticCompositionLocalOf<() -> Unit> { {} }

/** The row in Settings that opens Remote buttons: how many have a new job, or that Lounge is not allowed to see them. */
@Composable
internal fun RemoteButtonsRow(changed: Int, focusRequester: FocusRequester?) {
    val colors = LoungeTheme.colors
    val onClick = LocalOpenRemoteButtons.current
    val on by RemoteButtonKeys.on.collectAsStateWithLifecycle()
    SheetRow(
        icon = SettingsGlyphs.Remote,
        title = stringResource(R.string.remote_buttons_title),
        subtitle = stringResource(R.string.remote_buttons_subtitle),
        subtitleLines = WHOLE,
        value = when {
            changed == 0 -> null
            !on -> stringResource(R.string.sheets_not_allowed)
            else -> pluralStringResource(R.plurals.remote_buttons_changed, changed, changed)
        },
        accent = if (on && changed > 0) colors.signal else colors.dust,
        onClick = onClick,
        focusRequester = focusRequester,
    )
}

/** Whether [action] is one of Lounge's own jobs for a button, and not an app or an input. */
private fun ownJob(action: String): Boolean =
    action == RemoteButtons.HOME || action == RemoteButtons.ALL_APPS || action == RemoteButtons.ASK || action == RemoteButtons.TELL ||
        action == RemoteButtons.CONTROLS || action == RemoteButtons.SCREENSAVER

/** The glyph or picture a row shows for what a button opens. */
private class JobMark(val icon: ImageVector?, val picture: (@Composable RowScope.() -> Unit)?)

@Composable
private fun markFor(snapshot: HomeSnapshot, action: String): JobMark {
    if (action == RemoteButtons.HOME) return JobMark(SettingsGlyphs.Home, null)
    if (action == RemoteButtons.ALL_APPS) return JobMark(LoungeIcons.Apps, null)
    if (action == RemoteButtons.ASK) return JobMark(LoungeIcons.Mic, null)
    if (action == RemoteButtons.TELL) return JobMark(LoungeIcons.Bell, null)
    if (action == RemoteButtons.CONTROLS) return JobMark(LoungeIcons.Tv, null)
    if (action == RemoteButtons.SCREENSAVER) return JobMark(LoungeIcons.Frame, null)
    val tile = tileFor(snapshot, action)
    val app = tile?.id?.takeIf { it.startsWith("app:") }?.removePrefix("app:")
    return when {
        app != null -> JobMark(null) { AppIcon(app, tile.iconPath) }
        tile != null -> JobMark(LoungeIcons.Hdmi, null)
        else -> JobMark(LoungeIcons.Info, null)
    }
}

/**
 * Remote buttons: the buttons given a new job, and the way to give one. Nothing is picked from
 * a list of buttons. The person presses the one they mean and its choices open.
 */
@Composable
fun RemoteButtonsSheet(
    buttons: List<RemoteButton>,
    snapshot: HomeSnapshot,
    /** Whether Power Setup is connected, and so can turn the key service on in one press. */
    powerReady: Boolean,
    /** Turns the key service on through Power Setup, and says whether its command ran. */
    onAllowWithPower: suspend () -> Boolean,
    onPowerSetup: () -> Unit,
    onChange: (RemoteKey) -> Unit,
    /** The person turned the key service off here, so its being off is no news to them. */
    onTurnedOff: () -> Unit,
    /** Whether the key service takes the Home button and opens Lounge, on a TV where Lounge is not the home screen. */
    homeButton: Boolean,
    /** Whether a press of Home has reached Lounge since that was turned on, so it is known to work on this TV. */
    homeButtonSeen: Boolean,
    onHomeButton: (Boolean) -> Unit,
    say: (String) -> Unit,
    firstFocus: FocusRequester,
    /** The button whose choices Back just left, to put focus on its row. */
    returnTo: RemoteKey?,
) {
    val colors = LoungeTheme.colors
    val sounds = LoungeTheme.sounds
    val context = LocalContext.current
    val resources = LocalResources.current
    val scope = rememberCoroutineScope()
    val allowed by RemoteButtonKeys.on.collectAsStateWithLifecycle()
    var asking by remember { mutableStateOf(false) }
    // Another app coming up while this waited is how a button the TV keeps to itself shows.
    var wentAway by remember { mutableStateOf(false) }
    var cameBack by remember { mutableStateOf(false) }
    // Home just given to Lounge, waiting for a press of it to find out whether the TV hands it over.
    var tryingHome by remember { mutableStateOf(false) }
    var leftWhileTrying by remember { mutableStateOf(false) }
    val seenNow = rememberUpdatedState(homeButtonSeen)
    var isHome by remember { mutableStateOf(isDefaultHome(context)) }
    // On in Android's settings but not started is told apart from off, as Settings, Access does.
    var listed by remember { mutableStateOf(buttonPressesListed(context)) }
    fun endTry(trial: HomeTrial) {
        if (trial == HomeTrial.Waiting) return
        tryingHome = false
        leftWhileTrying = false
        say(resources.getString(if (trial == HomeTrial.Works) R.string.remote_buttons_home_works else R.string.remote_buttons_home_not_reached))
    }
    LifecycleEventEffect(Lifecycle.Event.ON_PAUSE) {
        if (tryingHome) leftWhileTrying = true else if (allowed && !asking) wentAway = true
    }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) {
        asking = false
        isHome = isDefaultHome(context).also(RemoteButtonKeys::noteHome)
        listed = buttonPressesListed(context)
        if (wentAway) cameBack = true
        // Back in Lounge is where the try is told how it went, once the key service has had a moment to note a press.
        if (tryingHome && leftWhileTrying) scope.launch {
            delay(HOME_NOTED_MS)
            endTry(HomeButton.trial(heard = false, seen = seenNow.value, cameBack = true))
        }
    }
    if (tryingHome) {
        val heardNow = rememberUpdatedState { endTry(HomeButton.trial(heard = true, seen = seenNow.value, cameBack = false)) }
        // Only while Lounge is in front, so a press made in another app still opens Lounge.
        LifecycleResumeEffect(Unit) {
            val heard = { heardNow.value() }
            RemoteButtonKeys.listenForHome(heard)
            onPauseOrDispose { RemoteButtonKeys.stopListeningForHome(heard) }
        }
    }
    val pressRow = remember { FocusRequester() }
    val rows = remember { HashMap<RemoteKey, FocusRequester>() }
    val returning = returnTo?.let { RemoteButtons.find(buttons, it) }
    // A job just chosen is saved a moment after this opens, so its row takes focus when it arrives.
    var landed by remember { mutableStateOf(returnTo == null || returning != null) }
    LaunchedEffect(buttons) {
        val row = returning?.let { rows[it.key] }
        if (!landed && row != null) landed = runCatching { row.requestFocus() }.isSuccess
    }
    // Allowed from here while this is open, there is now a row that says what to do next.
    var askedHere by remember { mutableStateOf(false) }
    LaunchedEffect(allowed) {
        if (allowed && askedHere) runCatching { pressRow.requestFocus() }
        askedHere = false
    }
    if (allowed) HearButtons { key -> onChange(key) }

    LaunchedEffect(allowed) { listed = buttonPressesListed(context) }
    val watch = LocalHoldWatch.current
    val state = Holds.buttonPresses(allowed, listed)
    // Pressed here, the person wants it running whether or not anything needs it now.
    val restart = Holds.repair(Lost.ButtonsStalled, powerReady, watch?.canWriteSettings == true)

    fun allow() {
        if (asking) return
        askedHere = true
        if (state == ButtonPressesState.Stalled && restart == Repair.OwnSetting && watch != null) {
            asking = true
            scope.launch {
                if (!watch.startButtonPresses()) say(resources.getString(R.string.holds_buttons_not_mended))
                listed = buttonPressesListed(context)
                asking = false
            }
            return
        }
        if (powerReady) {
            asking = true
            scope.launch {
                // The command can run and Android still not start the service, so the service is what says it worked.
                val on = onAllowWithPower() && withTimeoutOrNull(SERVICE_SETTLE_MS) { RemoteButtonKeys.on.first { it } } != null
                if (!on) say(resources.getString(R.string.remote_buttons_access_failed))
                listed = buttonPressesListed(context)
                asking = false
            }
            return
        }
        val noScreen = {
            asking = false
            say(resources.getString(R.string.remote_buttons_access_no_screen))
            onPowerSetup()
        }
        asking = true
        if (!leaveForAccessibility(context, scope, buttonPressesListed(context), say, noScreen)) noScreen()
    }

    /** Gives Home to Lounge and asks for a press of it at once, so a TV that keeps Home to itself shows straight away. */
    fun switchHome() {
        sounds?.tick()
        when {
            homeButton -> {
                tryingHome = false
                leftWhileTrying = false
                onHomeButton(false)
                say(resources.getString(R.string.remote_buttons_home_off))
            }
            !allowed -> say(resources.getString(R.string.remote_buttons_home_needs_access))
            else -> {
                onHomeButton(true)
                tryingHome = true
                leftWhileTrying = false
                say(resources.getString(R.string.remote_buttons_home_try))
            }
        }
    }

    SheetHeading(stringResource(R.string.remote_buttons_title), stringResource(R.string.remote_buttons_about))
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (allowed) {
            key("press") {
                SheetRow(
                    icon = null,
                    leading = { WaitingLamp() },
                    title = stringResource(R.string.remote_buttons_press),
                    subtitle = stringResource(if (cameBack) R.string.remote_buttons_kept_by_tv else R.string.remote_buttons_press_about),
                    subtitleLines = WHOLE,
                    onClick = { say(resources.getString(R.string.remote_buttons_press_say)) },
                    modifier = Modifier.focusRequester(pressRow),
                    focusRequester = firstFocus.takeIf { returning == null },
                )
            }
        }
        if (buttons.isNotEmpty()) {
            SheetGroup(stringResource(R.string.remote_buttons_changed_group))
            buttons.forEach { button ->
                key(button.key) {
                    val own = ownJob(button.action)
                    val tile = if (own) null else tileFor(snapshot, button.action)
                    val missing = !own && tile == null && snapshot.revision > 0uL
                    val mark = markFor(snapshot, button.action)
                    SheetRow(
                        icon = mark.icon,
                        leading = mark.picture,
                        title = buttonName(resources, button.key),
                        subtitle = stringResource(R.string.start_with_missing).takeIf { missing },
                        value = when (button.action) {
                            RemoteButtons.HOME -> stringResource(R.string.start_with_home)
                            RemoteButtons.ALL_APPS -> stringResource(DesignR.string.common_all_apps)
                            RemoteButtons.ASK -> stringResource(R.string.ask_title)
                            RemoteButtons.TELL -> stringResource(R.string.remote_buttons_job_tell)
                            RemoteButtons.CONTROLS -> stringResource(DesignR.string.common_tv_controls)
                            RemoteButtons.SCREENSAVER -> stringResource(DesignR.string.common_screensaver)
                            else -> tile?.title ?: button.title
                        },
                        accent = when {
                            !allowed -> colors.dust
                            missing -> colors.ember
                            else -> colors.signal
                        },
                        onClick = { sounds?.tick(); onChange(button.key) },
                        modifier = Modifier.focusRequester(rows.getOrPut(button.key) { FocusRequester() }),
                        focusRequester = firstFocus.takeIf { returning?.key == button.key },
                    )
                }
            }
        }
        // Offered while another home screen answers Home, as the second way after Power Setup.
        val homeRow = !isHome || homeButton
        val standing = HomeButton.standing(homeButton, homeButtonSeen, isHome, allowed)
        if (homeRow) {
            key("home") {
                if (allowed || buttons.isNotEmpty()) {
                    Spacer(Modifier.height(8.dp))
                    Hairline(Modifier.fillMaxWidth())
                }
                SheetRow(
                    icon = SettingsGlyphs.Home,
                    title = stringResource(R.string.remote_buttons_home_title),
                    subtitle = stringResource(
                        when (standing) {
                            HomeStanding.Off -> R.string.remote_buttons_home_about
                            HomeStanding.LoungeIsHome -> R.string.remote_buttons_home_is_home
                            HomeStanding.NeedsService -> R.string.remote_buttons_home_needs_access
                            HomeStanding.NotSeen -> if (tryingHome) R.string.remote_buttons_home_try else R.string.remote_buttons_home_unseen
                            HomeStanding.Works -> R.string.remote_buttons_home_on_about
                        },
                    ),
                    subtitleLines = WHOLE,
                    value = stringResource(if (homeButton) DesignR.string.common_on else DesignR.string.common_off),
                    accent = if (standing == HomeStanding.Works && allowed) colors.signal else colors.dust,
                    onClick = ::switchHome,
                )
            }
        }
        key("access") {
            if (!homeRow && (allowed || buttons.isNotEmpty())) {
                Spacer(Modifier.height(8.dp))
                Hairline(Modifier.fillMaxWidth())
            }
            SheetRow(
                icon = LoungeIcons.Show,
                title = stringResource(R.string.remote_buttons_access),
                subtitle = when {
                    state == ButtonPressesState.Stalled -> stringResource(
                        R.string.holds_two_sentences,
                        stringResource(R.string.holds_buttons_stalled),
                        stringResource(
                            when (restart) {
                                Repair.PowerSetup -> R.string.holds_ok_power_setup_mends
                                Repair.OwnSetting -> R.string.holds_ok_mends
                                Repair.ByHand -> R.string.holds_ok_accessibility_again
                            },
                        ),
                    )
                    allowed -> stringResource(R.string.remote_buttons_access_on_about)
                    powerReady -> stringResource(R.string.remote_buttons_access_about_power)
                    else -> stringResource(R.string.remote_buttons_access_about)
                },
                subtitleLines = WHOLE,
                // Turning it on can take a while, and the row says that it is at it.
                value = stringResource(
                    when {
                        asking && state != ButtonPressesState.Running -> R.string.onboarding_home_working
                        state == ButtonPressesState.Running -> DesignR.string.common_on
                        state == ButtonPressesState.Stalled -> R.string.holds_value_stopped
                        else -> R.string.sheets_not_allowed
                    },
                ),
                accent = when (state) {
                    ButtonPressesState.Running -> colors.signal
                    ButtonPressesState.Stalled -> colors.ember
                    ButtonPressesState.Off -> colors.dust
                },
                onClick = {
                    sounds?.tick()
                    if (allowed) {
                        onTurnedOff()
                        RemoteButtonKeys.turnOff()
                        say(resources.getString(R.string.remote_buttons_access_off))
                    } else {
                        allow()
                    }
                },
                focusRequester = firstFocus.takeIf { !allowed && returning == null },
            )
        }
    }
    // Android's own prompt reads as a warning, so what it means here is said before anyone meets it.
    if (state == ButtonPressesState.Off) SheetFootnote(stringResource(R.string.remote_buttons_access_warning), stringResource(R.string.remote_buttons_access_only))
}

/** How long Android is given to start the key service after it is turned on here, which a TCL TV takes the longest over. */
private const val SERVICE_SETTLE_MS = HoldWatch.RESTART_SETTLE_MS

/** How long the key service is given to note a press of Home that brought Lounge back. */
private const val HOME_NOTED_MS = 600L

/**
 * What one remote button opens: its own job, one of Lounge's, one of the TV's inputs or an app.
 * The one in use carries the word for it, and choosing goes back to the list of buttons.
 * Pressing another button brings up that button's choices instead.
 */
@Composable
fun RemoteButtonJobSheet(
    button: RemoteKey,
    /** The job the button has now, or null while it does its own. */
    job: RemoteButton?,
    snapshot: HomeSnapshot,
    /** Whether Ask AI is on, so a button may be given to it. */
    askAi: Boolean,
    /** Whether the home is told what happens on this TV, so a button may be given to an automation there. */
    tellsHome: Boolean,
    /** Whether the TV controls are left on in Settings, so a button may open them. */
    tvControls: Boolean,
    /** An action and the title it goes by, or nulls for the button's own job. */
    onChoose: (action: String?, title: String?) -> Unit,
    onOther: (RemoteKey) -> Unit,
    firstFocus: FocusRequester,
) {
    val colors = LoungeTheme.colors
    val sounds = LoungeTheme.sounds
    val resources = LocalResources.current
    val inUse = stringResource(R.string.sheets_language_in_use)
    val homeTitle = stringResource(R.string.start_with_home)
    val chosen = job?.action
    val inputs = inputsOf(snapshot)
    val apps = snapshot.allApps
    val allAppsTitle = stringResource(DesignR.string.common_all_apps)
    val askTitle = stringResource(R.string.ask_title)
    val tellTitle = stringResource(R.string.remote_buttons_job_tell)
    val controlsTitle = stringResource(DesignR.string.common_tv_controls)
    val screensaverTitle = stringResource(DesignR.string.common_screensaver)
    val known = chosen?.takeIf { ownJob(it) || tileFor(snapshot, it) != null }
    // A choice the TV does not have now is listed by the name it was chosen under, so it can be seen and changed.
    val missing = job?.title?.takeIf { chosen != null && known == null }
    HearButtons { other -> if (!other.sameButton(button)) onOther(other) }

    SheetHeading(buttonName(resources, button), stringResource(R.string.remote_buttons_job_about))
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        SheetRow(
            icon = SettingsGlyphs.Remote,
            title = stringResource(R.string.remote_buttons_job_own),
            subtitle = stringResource(R.string.remote_buttons_job_own_about),
            value = inUse.takeIf { chosen == null },
            accent = colors.signal,
            onClick = { sounds?.tick(); onChoose(null, null) },
            focusRequester = firstFocus.takeIf { chosen == null },
        )
        SheetRow(
            icon = SettingsGlyphs.Home,
            title = homeTitle,
            value = inUse.takeIf { chosen == RemoteButtons.HOME },
            accent = colors.signal,
            onClick = { sounds?.tick(); onChoose(RemoteButtons.HOME, homeTitle) },
            focusRequester = firstFocus.takeIf { chosen == RemoteButtons.HOME },
        )
        SheetRow(
            icon = LoungeIcons.Apps,
            title = allAppsTitle,
            value = inUse.takeIf { chosen == RemoteButtons.ALL_APPS },
            accent = colors.signal,
            onClick = { sounds?.tick(); onChoose(RemoteButtons.ALL_APPS, allAppsTitle) },
            focusRequester = firstFocus.takeIf { chosen == RemoteButtons.ALL_APPS },
        )
        // A button already given to Ask AI keeps its row while Ask AI is off, where it listens for a search.
        if (askAi || chosen == RemoteButtons.ASK) {
            SheetRow(
                icon = LoungeIcons.Mic,
                title = askTitle,
                subtitle = stringResource(R.string.remote_buttons_job_ask_about),
                subtitleLines = WHOLE,
                value = inUse.takeIf { chosen == RemoteButtons.ASK },
                accent = colors.signal,
                onClick = { sounds?.tick(); onChoose(RemoteButtons.ASK, askTitle) },
                focusRequester = firstFocus.takeIf { chosen == RemoteButtons.ASK },
            )
        }
        // A button already given to the TV controls keeps its row after they are turned off, so it can be changed.
        if (tvControls || chosen == RemoteButtons.CONTROLS) {
            SheetRow(
                icon = LoungeIcons.Tv,
                title = controlsTitle,
                subtitle = stringResource(R.string.remote_buttons_job_controls_about),
                subtitleLines = WHOLE,
                value = inUse.takeIf { chosen == RemoteButtons.CONTROLS },
                accent = colors.signal,
                onClick = { sounds?.tick(); onChoose(RemoteButtons.CONTROLS, controlsTitle) },
                focusRequester = firstFocus.takeIf { chosen == RemoteButtons.CONTROLS },
            )
        }
        SheetRow(
            icon = LoungeIcons.Frame,
            title = screensaverTitle,
            subtitle = stringResource(R.string.remote_buttons_job_screensaver_about),
            subtitleLines = WHOLE,
            value = inUse.takeIf { chosen == RemoteButtons.SCREENSAVER },
            accent = colors.signal,
            onClick = { sounds?.tick(); onChoose(RemoteButtons.SCREENSAVER, screensaverTitle) },
            focusRequester = firstFocus.takeIf { chosen == RemoteButtons.SCREENSAVER },
        )
        // A button already given to the home keeps its row after the address is taken away, so it can be changed.
        if (tellsHome || chosen == RemoteButtons.TELL) {
            SheetRow(
                icon = LoungeIcons.Bell,
                title = tellTitle,
                subtitle = stringResource(R.string.remote_buttons_job_tell_about),
                subtitleLines = WHOLE,
                value = inUse.takeIf { chosen == RemoteButtons.TELL },
                accent = colors.signal,
                onClick = { sounds?.tick(); onChoose(RemoteButtons.TELL, tellTitle) },
                focusRequester = firstFocus.takeIf { chosen == RemoteButtons.TELL },
            )
        }
        missing?.let { title ->
            SheetRow(
                icon = LoungeIcons.Info,
                title = title,
                subtitle = stringResource(R.string.start_with_missing),
                value = inUse,
                accent = colors.signal,
                onClick = {},
                focusRequester = firstFocus,
            )
        }
        if (inputs.isNotEmpty()) {
            SheetGroup(stringResource(R.string.start_with_inputs))
            inputs.forEach { tile ->
                SheetRow(
                    icon = LoungeIcons.Hdmi,
                    title = tile.title,
                    value = inUse.takeIf { chosen == tile.action },
                    accent = colors.signal,
                    onClick = { sounds?.tick(); onChoose(tile.action, tile.title) },
                    focusRequester = firstFocus.takeIf { known == tile.action },
                )
            }
        }
        if (apps.isNotEmpty()) {
            SheetGroup(stringResource(R.string.start_with_apps))
            apps.forEach { tile ->
                key(tile.id) {
                    SheetRow(
                        icon = null,
                        leading = { AppIcon(tile.id.removePrefix("app:"), tile.iconPath) },
                        title = tile.title,
                        value = inUse.takeIf { chosen == tile.action },
                        accent = colors.signal,
                        onClick = { sounds?.tick(); onChoose(tile.action, tile.title) },
                        focusRequester = firstFocus.takeIf { known == tile.action },
                    )
                }
            }
        }
    }
}
