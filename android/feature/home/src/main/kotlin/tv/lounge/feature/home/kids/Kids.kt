package tv.lounge.feature.home.kids

import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.res.Resources
import android.provider.Settings
import android.text.format.DateFormat
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.tv.material3.Icon
import androidx.tv.material3.Text
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import tv.lounge.core.CoreClient
import tv.lounge.core.HomeSnapshot
import tv.lounge.core.KidsBedtime
import tv.lounge.core.KidsLeave
import tv.lounge.core.KidsRest
import tv.lounge.core.KidsStatus
import tv.lounge.core.Tile
import tv.lounge.core.reason
import tv.lounge.design.ButtonKind
import tv.lounge.design.Dimens
import tv.lounge.design.LoungeButton
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.Presence
import tv.lounge.design.R as DesignR
import tv.lounge.design.Words
import tv.lounge.design.is24HourClock
import tv.lounge.design.sounds
import tv.lounge.platform.HomeAlert
import tv.lounge.platform.Prefs
import tv.lounge.power.PowerSetup
import tv.lounge.power.PowerSetupOwner
import tv.lounge.power.PowerStatus
import java.time.Instant
import java.time.LocalTime
import java.time.ZoneId
import java.time.format.TextStyle
import tv.lounge.feature.home.FocusRegion
import tv.lounge.feature.home.HomeState
import tv.lounge.feature.home.Overlay
import tv.lounge.feature.home.R
import tv.lounge.feature.home.SofaMark
import tv.lounge.feature.home.WhileStarted
import tv.lounge.feature.home.about.shown
import tv.lounge.feature.home.ask.line
import tv.lounge.feature.home.ask.readAsk
import tv.lounge.feature.home.closeUp
import tv.lounge.feature.home.inChinese
import tv.lounge.feature.home.inKidsMode
import tv.lounge.feature.home.isDefaultHome
import tv.lounge.feature.home.nameComma
import tv.lounge.feature.home.notifications.AlertPopups
import tv.lounge.feature.home.notifications.AppIcon
import tv.lounge.feature.home.notifications.OverAppsRow
import tv.lounge.feature.home.requestWhenReady
import tv.lounge.feature.home.screensaver.words
import tv.lounge.feature.home.search.PanelCard
import tv.lounge.feature.home.sheets.SheetFootnote
import tv.lounge.feature.home.sheets.SheetGroup
import tv.lounge.feature.home.sheets.SheetHeading
import tv.lounge.feature.home.sheets.SheetRow
import tv.lounge.feature.home.sheets.WHOLE
import tv.lounge.feature.home.title

/** How many arrow presses a code has. */
internal const val KIDS_CODE_LENGTH = 4

/** Every app a remote's button or a voice could open: all that have a place on a TV's or a phone's home. */
internal fun launchable(context: Context): List<String> {
    val found = LinkedHashSet<String>()
    for (category in listOf(Intent.CATEGORY_LEANBACK_LAUNCHER, Intent.CATEGORY_LAUNCHER)) {
        context.packageManager.queryIntentActivities(Intent(Intent.ACTION_MAIN).addCategory(category), 0).forEach { found += it.activityInfo.packageName }
    }
    return found.toList()
}

/**
 * What Kids mode never holds closed: Lounge itself, any other home screen, the keyboard, the
 * TV's own Settings, which a parent may need to get the TV out of trouble, and Shizuku, which
 * Power Setup may need to let the apps go again.
 */
internal fun neverHeld(context: Context): Set<String> {
    val pm = context.packageManager
    val settings = pm.resolveActivity(Intent(Settings.ACTION_SETTINGS), 0)?.activityInfo?.packageName
    val homes = pm.queryIntentActivities(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME), 0).map { it.activityInfo.packageName }
    val keyboard = Settings.Secure.getString(context.contentResolver, Settings.Secure.DEFAULT_INPUT_METHOD)?.substringBefore('/')
    return setOfNotNull(context.packageName, settings, keyboard, SHIZUKU) + homes
}

/** Whether Android holds [packageName] closed, as Kids mode does with Power Setup. */
internal fun isSuspended(context: Context, packageName: String): Boolean =
    runCatching { context.packageManager.getApplicationInfo(packageName, 0).flags and ApplicationInfo.FLAG_SUSPENDED != 0 }.getOrDefault(false)

/** The apps to hold closed while Kids mode is on: all of [all] but the allowed and the never held. */
internal fun toHold(all: List<String>, allowed: Set<String>, never: Set<String>): List<String> = all.filter { it !in allowed && it !in never }

/** The packages of the apps a kids home lists, which are the allowed ones still installed. */
internal fun allowedPackages(apps: List<Tile>): List<String> = apps.map { it.id.removePrefix("app:") }

/** What Kids mode holds: all but [apps], which is none of them while it [rests]. */
internal data class KidsHold(val apps: List<String>, val rests: Boolean)

/** What a home says Kids mode holds, read from the one snapshot so the two parts always agree. Null while the mode is off. */
internal fun kidsHold(snapshot: HomeSnapshot): KidsHold? = when {
    !snapshot.kids -> null
    snapshot.kidsRest != null -> KidsHold(emptyList(), rests = true)
    else -> KidsHold(allowedPackages(snapshot.allApps), rests = false)
}

/** What Kids mode's lock does on the TV, so the lock can be tried without one. */
internal interface KidsHands {
    /** Whether Power Setup is connected, as it changes. */
    val ready: Flow<Boolean>
    /** Whether a connection made before may come back by itself, once it is asked for. */
    val mayConnect: Boolean
    suspend fun connect()
    fun launchable(): List<String>
    fun neverHeld(): Set<String>
    fun suspended(packageName: String): Boolean
    /** Holds [packages] closed, or lets them go. False when that could not be asked. */
    suspend fun hold(packages: List<String>, held: Boolean): Boolean
    /** Closes [packages] and brings Lounge to the front. True when that worked. */
    suspend fun close(packages: List<String>): Boolean
    /** Whether the system says the TV is awake, rather than on its screensaver or asleep. Null when it cannot be asked. */
    suspend fun awake(): Boolean?
    /** Whether apps are held on Kids mode's account, and which, as kept on record. */
    suspend fun record(): Pair<Boolean?, Set<String>>
    /** Puts on record that apps are held, or that none are. False when that was not saved. */
    suspend fun setHeld(held: Boolean): Boolean
    suspend fun addHeld(packages: List<String>): Boolean
}

private class AndroidKidsHands(private val context: Context, private val power: PowerSetup, private val prefs: Prefs) : KidsHands {
    override val ready: Flow<Boolean> = power.status.map { it is PowerStatus.Ready }
    override val mayConnect: Boolean get() = power.hasKey || power.shizukuInstalled
    override suspend fun connect() { runCatching { power.refresh() } }
    override fun launchable(): List<String> = launchable(context)
    override fun neverHeld(): Set<String> = neverHeld(context)
    override fun suspended(packageName: String): Boolean = isSuspended(context, packageName)
    override suspend fun hold(packages: List<String>, held: Boolean): Boolean = runCatching { power.hold(packages, held) }.isSuccess
    override suspend fun close(packages: List<String>): Boolean = runCatching { power.closeForKids(packages).ok }.getOrDefault(false)
    override suspend fun awake(): Boolean? = kidsAwake(power)
    override suspend fun record(): Pair<Boolean?, Set<String>> = prefs.all.first().let { it.kidsHeld to it.kidsHeldApps }
    override suspend fun setHeld(held: Boolean): Boolean = prefs.setKidsHeld(held)
    override suspend fun addHeld(packages: List<String>): Boolean = prefs.addKidsHeld(packages)
}

/**
 * Holds every app Kids mode does not allow closed while the mode is on, every app while it rests,
 * and lets them go when it ends. It runs for as long as the app does, so it follows a change made
 * from a phone or the end of a rest while another app is on the screen.
 */
class KidsLock internal constructor(private val hands: KidsHands, private val checkMs: Long = HELD_CHECK_MS, private val againMs: Long = RELEASE_AGAIN_MS) {
    constructor(context: Context, power: PowerSetup, prefs: Prefs) : this(AndroidKidsHands(context, power, prefs))

    /** Whether the apps were closed for the rest under way, so they are closed once for each. */
    @Volatile private var closedForRest = false

    /**
     * Follows the home in [snapshots]. As a rest starts the apps are closed and Lounge brought
     * forward only while the TV is awake, since that would end a screensaver: the system is asked,
     * and where it cannot be, [watched] says whether someone is at the TV. A TV asleep or on its
     * screensaver is closed for when [watched] next says someone is. [allowedApps] reads the apps
     * the mode allows.
     */
    suspend fun follow(snapshots: Flow<HomeSnapshot>, watched: Flow<Boolean>, allowedApps: suspend () -> List<String>) {
        val held = snapshots.map(::kidsHold).distinctUntilChanged()
        combine(held, hands.ready.distinctUntilChanged(), watched.distinctUntilChanged()) { h, ready, w -> Triple(h, ready, w) }.collectLatest { (h, connected, someone) ->
            if (h?.rests != true) closedForRest = false
            withContext(Dispatchers.IO) {
                when {
                    h == null -> release(connected)
                    // The allowed apps are the only ones a child can have open, so they are what is closed.
                    h.rests && !closedForRest -> hold(h.apps, connected) {
                        if (hands.awake() ?: someone) {
                            val never = hands.neverHeld()
                            hands.close(allowedApps().filter { it !in never }).also { if (it) closedForRest = true }
                        } else {
                            true
                        }
                    }
                    else -> hold(h.apps, connected)
                }
            }
        }
    }

    /** Holds all but [allowed], and after each round runs [then] until it says it is done. */
    private suspend fun hold(allowed: List<String>, connected: Boolean, then: (suspend () -> Boolean)? = null) {
        if (!connected) {
            // A connection made before comes back by itself after a restart, once it is asked for.
            while (hands.mayConnect) {
                hands.connect()
                delay(checkMs)
            }
            return
        }
        var noted = false
        val never = hands.neverHeld()
        // What Android will not hold is asked for once and then left alone.
        val refused = HashSet<String>()
        var after = then
        // Looked at again now and then, so a newly installed app is held and a failed try is made again.
        while (true) {
            val free = allowed.filter(hands::suspended)
            if (free.isNotEmpty()) hands.hold(free, false)
            val open = toHold(hands.launchable(), allowed.toSet(), never).filter { it !in refused && !hands.suspended(it) }
            // On record first: an app held closed with nothing to say so would stay closed for good,
            // and one that someone else holds is not let go with these.
            if (!noted) noted = hands.setHeld(true)
            if (open.isNotEmpty() && noted && hands.addHeld(open) && hands.hold(open, true)) {
                refused += open.filterNot(hands::suspended)
            }
            if (after?.invoke() == true) after = null
            delay(checkMs)
        }
    }

    private suspend fun release(connected: Boolean) {
        val (held, apps) = hands.record()
        if (held == false || (held == null && !connected)) return
        // With no list on record, as after Lounge's storage was cleared, any held app may be one of its own.
        val ours = apps.ifEmpty { hands.launchable().toSet() }
        var tries = 0
        while (true) {
            val still = ours.filter(hands::suspended)
            if (still.isEmpty()) break
            // One that stays held after a few tries is held by something else, and is left to it.
            if (hands.hold(still, false) && ++tries >= RELEASE_TRIES) break
            delay(if (tries == 0) checkMs else againMs)
        }
        hands.setHeld(false)
    }
}

/**
 * Tells the child a few minutes before Kids mode's time ends, in a pop-up over whatever is on the
 * screen. Over another app it shows only where a pop-up can.
 */
suspend fun warnKids(context: Context, alerts: AlertPopups, snapshots: Flow<HomeSnapshot>) {
    snapshots
        .map { it.kidsEnding.takeIf { _ -> it.kids } }
        .distinctUntilChanged { a, b -> (a == null) == (b == null) && a?.bedtime == b?.bedtime }
        .collect { ending ->
            if (ending == null) return@collect
            val minutes = ((ending.atMs - System.currentTimeMillis() + 59_999) / 60_000).toInt()
            if (minutes < 1) return@collect
            val words = context.resources
            val title = words.getQuantityString(if (ending.bedtime) R.plurals.kids_warn_bedtime else R.plurals.kids_warn_time, minutes, minutes)
            withContext(Dispatchers.IO) { runCatching { alerts.show(HomeAlert(title, words.getString(R.string.kids_warn_message), null, WARNING_SECONDS)) } }
        }
}

/** Whether the system says the TV is awake, asked through Power Setup. Null when it cannot be asked. */
suspend fun kidsAwake(power: PowerSetup): Boolean? = power.wakefulness()?.let { it == "Awake" }

/** What the code panel offers once the right code is in while Kids mode rests: more time, or leaving. */
internal class KidsRestChoices(val check: suspend (String) -> KidsLeave, val more: suspend (Int) -> Result<Unit>, val leave: suspend () -> Unit)

/**
 * Kids mode over the home: it closes what a grown-up had open as the mode starts, keeps the top
 * bar told of a reset under way, shows the rest screen once the time is up, and shows the panel
 * that takes the code.
 */
@Composable
internal fun KidsLayer(state: HomeState, snapshot: HomeSnapshot, core: CoreClient, say: (String) -> Unit, onClose: () -> Unit) {
    val kids = snapshot.kids
    val rest = snapshot.kidsRest.takeIf { kids }
    state.kidsResting = rest != null
    // Resting, nothing stays open over the home but the code panel. When the time comes back,
    // focus leaves the rest screen for the top bar, since what it was on is gone.
    var rested by remember { mutableStateOf(false) }
    LaunchedEffect(rest != null) {
        if (rest != null) {
            rested = true
            if (state.overlay != Overlay.None && state.overlay !is Overlay.KidsCode) {
                state.sheetTrail.clear()
                state.sheetLeft = null
                state.opener = null
                onClose()
            }
        } else if (rested) {
            rested = false
            if (kids && state.overlay == Overlay.None) state.topBarFocus.requestWhenReady()
        }
    }
    LaunchedEffect(kids) {
        if (kids && state.overlay.inKidsMode() != state.overlay) {
            state.sheetTrail.clear()
            state.sheetLeft = null
            // The button that opened Settings is the way out of the mode now, so focus goes to the Stage.
            state.opener = null
            state.region = FocusRegion.Stage
            onClose()
        }
        state.readAsk(core)
    }
    // Asked for now and then while the mode is on and Lounge is in front, and again as the code
    // panel closes, where a reset starts. The core ends a reset that is due without being asked.
    val asked = state.overlay is Overlay.KidsCode
    var clockLine by remember { mutableStateOf<Int?>(null) }
    WhileStarted(kids, asked) {
        while (kids) {
            val status = withContext(Dispatchers.IO) { core.kidsStatus() }
            state.kidsEndsAt = status.resetAtMs
            clockLine = kidsClockLine(status)
            delay(RESET_CHECK_MS)
        }
        state.kidsEndsAt = null
        clockLine = null
    }
    Presence(rest) { resting, visibleState ->
        KidsRestScreen(resting, visibleState, codeOpen = state.overlay is Overlay.KidsCode, resetAt = state.kidsEndsAt) { state.overlay = Overlay.KidsCode() }
    }
    val held = kids && rest == null && rememberAllowedHeld(snapshot)
    KidsNotices(listOfNotNull(clockLine?.let { stringResource(it) }, stringResource(R.string.kids_held_home).takeIf { held }))
    val choices = remember(core) {
        KidsRestChoices(
            check = { code -> withContext(Dispatchers.IO) { core.checkKidsCode(code) } },
            more = { minutes -> withContext(Dispatchers.IO) { core.moreKidsTime(minutes) } },
            leave = { withContext(Dispatchers.IO) { core.endKids() } },
        )
    }
    Presence(state.overlay as? Overlay.KidsCode) { panel, visibleState ->
        val status by produceState<KidsStatus?>(null) { value = withContext(Dispatchers.IO) { core.kidsStatus() } }
        val saved = remember(panel) { booleanArrayOf(false) }
        KidsCodePanel(
            setting = panel.setting,
            visibleState = visibleState,
            status = status,
            restChoices = choices.takeIf { rest != null && !panel.setting },
            onLeave = { code -> withContext(Dispatchers.IO) { core.leaveKids(code) } },
            onSet = { code -> withContext(Dispatchers.IO) { core.setKidsCode(code) }.onSuccess { saved[0] = true } },
            onForgot = { withContext(Dispatchers.IO) { core.forgotKidsCode() }.resetAtMs },
            say = say,
            onDone = {
                // A code is chosen from the sheet in Settings, and leads back to it.
                if (panel.setting && !state.kids) {
                    state.sheetLeft = panel.copy(saved = saved[0])
                    state.overlay = Overlay.Kids
                } else {
                    onClose()
                }
            },
        )
    }
}

/**
 * The screen while Kids mode rests: the teddy bear on the sofa, one line saying why, and the way
 * in for grown-ups. Focus stays on that button whatever else on the home asks for it.
 */
@Composable
internal fun KidsRestScreen(rest: KidsRest, visibleState: MutableTransitionState<Boolean>, codeOpen: Boolean, resetAt: Long? = null, onGrownUps: () -> Unit) {
    val colors = LoungeTheme.colors
    val motion = LoungeTheme.motion
    val button = remember { FocusRequester() }
    var holdsFocus by remember { mutableStateOf(false) }
    val leaving = !visibleState.targetState
    LaunchedEffect(holdsFocus, codeOpen, leaving) {
        if (!holdsFocus && !codeOpen && !leaving) button.requestWhenReady()
    }
    val line = if (rest.bedtime) stringResource(R.string.kids_rest_bedtime, Words.clock(LocalResources.current, rest.untilMs, is24HourClock())) else stringResource(R.string.kids_rest_day)
    AnimatedVisibility(visibleState, enter = fadeIn(motion.timed(REST_FADE_MS)), exit = fadeOut(motion.timed(REST_FADE_MS))) {
        Box(
            Modifier
                .fillMaxSize()
                .background(colors.velvet)
                .onFocusChanged { holdsFocus = it.hasFocus }
                // There is one thing to press, so the arrows lead nowhere.
                .onPreviewKeyEvent { e -> e.key == Key.DirectionUp || e.key == Key.DirectionDown || e.key == Key.DirectionLeft || e.key == Key.DirectionRight }
                .focusGroup(),
            contentAlignment = Alignment.Center,
        ) {
            Column(horizontalAlignment = Alignment.CenterHorizontally, modifier = Modifier.widthIn(max = 1100.dp).padding(horizontal = 64.dp)) {
                SofaMark(168.dp, large = true, holiday = null, kids = true)
                Spacer(Modifier.height(48.dp))
                Text(line, style = LoungeTheme.typography.displayL, color = colors.limelight, textAlign = TextAlign.Center, modifier = Modifier.semantics { heading(); liveRegion = LiveRegionMode.Polite })
                Spacer(Modifier.height(56.dp))
                LoungeButton(stringResource(R.string.kids_grownups), onClick = onGrownUps, kind = ButtonKind.Secondary, icon = LoungeIcons.Lock, focusRequester = button)
                // The rest covers the top bar, so a forgotten code running out is said here instead.
                resetAt?.let {
                    Spacer(Modifier.height(32.dp))
                    Text(resetNotice(it), style = LoungeTheme.typography.meta, color = colors.houselight, textAlign = TextAlign.Center)
                }
            }
        }
    }
}

/**
 * Whether allowed apps are still held closed from a rest while Power Setup is not there to let
 * them go, looked at while Lounge is in front. Coming forward asks Power Setup to connect again.
 */
@Composable
private fun rememberAllowedHeld(snapshot: HomeSnapshot): Boolean {
    val context = LocalContext.current
    val power = (context.applicationContext as? PowerSetupOwner)?.power ?: return false
    val ready = power.status.collectAsStateWithLifecycle().value is PowerStatus.Ready
    val scope = rememberCoroutineScope()
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { scope.launch { runCatching { power.refresh() } } }
    val apps = allowedPackages(snapshot.allApps)
    var held by remember { mutableStateOf(false) }
    WhileStarted(apps, ready) {
        while (!ready) {
            held = withContext(Dispatchers.IO) { apps.any { isSuspended(context, it) } }
            delay(HELD_LOOK_MS)
        }
        held = false
    }
    return held
}

/** What the screen says of Kids mode's time waiting on the TV's clock, if it does. */
internal fun kidsClockLine(status: KidsStatus?): Int? = when {
    status == null -> null
    status.clockUnset -> R.string.kids_clock_unset
    status.clockAfterStart -> R.string.kids_clock_after_start
    status.clockWaiting -> R.string.kids_clock_waiting
    else -> null
}

/** Lines for grown-ups at the foot of the kids home, over the rest screen too. They take no focus. */
@Composable
private fun KidsNotices(lines: List<String>) {
    if (lines.isEmpty()) return
    val colors = LoungeTheme.colors
    Box(Modifier.fillMaxSize().padding(bottom = 48.dp), contentAlignment = Alignment.BottomCenter) {
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp)) {
            for (line in lines) {
                Text(
                    line,
                    style = LoungeTheme.typography.meta,
                    color = colors.houselight,
                    textAlign = TextAlign.Center,
                    modifier = Modifier
                        .widthIn(max = 900.dp)
                        .clip(RoundedCornerShape(16.dp))
                        .background(colors.curtain)
                        .padding(horizontal = 24.dp, vertical = 14.dp)
                        .semantics { liveRegion = LiveRegionMode.Polite },
                )
            }
        }
    }
}

private const val HELD_CHECK_MS = 30_000L
private const val HELD_LOOK_MS = 10_000L
private const val REST_FADE_MS = 600
private const val WARNING_SECONDS = 20
private const val RELEASE_TRIES = 3
private const val RELEASE_AGAIN_MS = 2_000L
private const val RESET_CHECK_MS = 30_000L
/** How long the code panel stays up with no key pressed, so a child who wandered in is not left there. */
private const val PANEL_IDLE_MS = 60_000L
/** How long an arrow of a code being chosen shows before it is a dot like the rest. */
private const val ARROW_SHOWN_MS = 900L
private const val SHIZUKU = "moe.shizuku.privileged.api"

/** When a reset that is under way ends Kids mode, in the few words the top bar has room for. */
@Composable
internal fun resetShort(atMs: Long): String = resetWords(R.string.kids_reset_short, atMs)

/** When a reset that is under way ends Kids mode, as a sentence. */
@Composable
private fun resetNotice(atMs: Long): String = resetWords(R.string.kids_reset_notice, atMs)

@Composable
private fun resetWords(@androidx.annotation.StringRes words: Int, atMs: Long): String {
    val context = LocalContext.current
    val resources = LocalResources.current
    val at = Instant.ofEpochMilli(atMs).atZone(ZoneId.systemDefault())
    val day = at.dayOfWeek.getDisplayName(TextStyle.FULL, resources.configuration.locales[0])
    if (inChinese(resources)) return chineseReset(resources, words, day, at.toLocalTime(), is24HourClock())
    return stringResource(words, day, DateFormat.getTimeFormat(context).format(java.util.Date(atMs)))
}

/** The same in Chinese, whose clock is worded as on Lounge's other screens and follows the day with no space. */
internal fun chineseReset(resources: Resources, @androidx.annotation.StringRes words: Int, day: String, time: LocalTime, is24Hour: Boolean): String =
    closeUp(resources.getString(words, day, Words.clock(resources, time, is24Hour)))

/**
 * The panel that takes four arrow presses. To leave Kids mode they are the code, shown only as
 * dots. With [setting] they are a new code, shown as arrows and asked for twice. [status] is how
 * the mode stood as the panel opened, once known. With [restChoices], while the mode rests, the
 * right code offers more time or leaving.
 */
@Composable
internal fun KidsCodePanel(
    setting: Boolean,
    visibleState: MutableTransitionState<Boolean>,
    status: KidsStatus?,
    restChoices: KidsRestChoices? = null,
    onLeave: suspend (String) -> KidsLeave,
    onSet: suspend (String) -> Result<Unit>,
    onForgot: suspend () -> Long?,
    say: (String) -> Unit,
    onDone: () -> Unit,
) {
    val colors = LoungeTheme.colors
    val resources = LocalResources.current
    val scope = rememberCoroutineScope()
    val sounds = LoungeTheme.sounds
    val catcher = remember { FocusRequester() }
    val back = remember { FocusRequester() }
    var entered by remember { mutableStateOf("") }
    var first by remember { mutableStateOf<String?>(null) }
    var note by remember { mutableStateOf<String?>(null) }
    var missed by remember { mutableStateOf(false) }
    var waitUntil by remember { mutableStateOf<Long?>(null) }
    var resetAt by remember { mutableStateOf<Long?>(null) }
    var forgetting by remember { mutableStateOf(false) }
    var checking by remember { mutableStateOf(false) }
    var keys by remember { mutableStateOf(0) }
    var shown by remember { mutableStateOf(-1) }
    var choosing by remember { mutableStateOf<KidsRestChoices?>(null) }
    var giving by remember { mutableStateOf(false) }
    LaunchedEffect(status) {
        if (status == null) return@LaunchedEffect
        waitUntil = status.waitUntilMs
        resetAt = status.resetAtMs
        // Opened during a wait, the panel offers the way out for a forgotten code at once.
        if (status.waitUntilMs != null) missed = true
    }
    LaunchedEffect(keys) {
        if (setting) return@LaunchedEffect
        delay(PANEL_IDLE_MS)
        onDone()
    }
    LaunchedEffect(shown) {
        if (shown < 0) return@LaunchedEffect
        delay(ARROW_SHOWN_MS)
        shown = -1
    }
    val now by produceState(System.currentTimeMillis(), waitUntil) {
        while (true) {
            value = System.currentTimeMillis()
            val until = waitUntil ?: break
            if (value >= until) {
                waitUntil = null
                break
            }
            delay(500)
        }
    }
    val waiting = waitUntil?.let { it > now } == true

    fun whole(code: String) {
        if (setting) {
            when (first) {
                null -> {
                    first = code
                    entered = ""
                }
                code -> scope.launch {
                    onSet(code).fold(
                        { say(resources.getString(R.string.kids_code_saved)); onDone() },
                        { first = null; entered = ""; note = it.reason },
                    )
                }
                else -> {
                    first = null
                    entered = ""
                    note = resources.getString(R.string.kids_code_mismatch)
                }
            }
            return
        }
        checking = true
        val rest = restChoices
        scope.launch {
            val left = rest?.check?.invoke(code) ?: onLeave(code)
            checking = false
            entered = ""
            when (left) {
                KidsLeave.Left -> if (rest != null) {
                    note = null
                    choosing = rest
                } else {
                    say(resources.getString(R.string.kids_left))
                    onDone()
                }
                is KidsLeave.Wrong -> {
                    missed = true
                    note = resources.getQuantityString(R.plurals.kids_code_wrong, left.triesLeft.toInt(), left.triesLeft.toInt())
                }
                is KidsLeave.Wait -> {
                    missed = true
                    note = null
                    waitUntil = left.untilMs
                }
            }
        }
    }

    fun press(arrow: Char) {
        if (waiting || checking || entered.length >= KIDS_CODE_LENGTH) return
        sounds?.tick()
        note = null
        entered += arrow
        if (entered.length < KIDS_CODE_LENGTH) {
            shown = entered.length - 1
            return
        }
        if (!setting) return whole(entered)
        // The last arrow of a code being chosen is shown for a moment like the others.
        shown = KIDS_CODE_LENGTH - 1
        checking = true
        scope.launch {
            delay(ARROW_SHOWN_MS / 2)
            checking = false
            whole(entered)
        }
    }

    val title = stringResource(
        when {
            choosing != null -> R.string.kids_rest_more_title
            forgetting -> R.string.kids_forgot_title
            !setting -> R.string.kids_code_leave_title
            first == null -> R.string.kids_code_choose_title
            else -> R.string.kids_code_again_title
        },
    )
    PanelCard(visibleState, pane = title, onDismiss = { if (forgetting) forgetting = false else onDone() }, width = 760.dp, onKey = { keys++ }) {
        Box(Modifier.size(96.dp).clip(CircleShape).background(colors.houselight.copy(alpha = 0.16f)), contentAlignment = Alignment.Center) {
            Icon(LoungeIcons.Lock, contentDescription = null, tint = colors.houselight, modifier = Modifier.size(44.dp))
        }
        Spacer(Modifier.height(24.dp))
        Text(title, style = LoungeTheme.typography.headline, color = colors.limelight, modifier = Modifier.semantics { heading() })
        Spacer(Modifier.height(10.dp))
        choosing?.let { rest ->
            // One choice is taken, so a second press before the panel closes does nothing.
            fun once(choice: suspend () -> Unit) {
                if (giving) return
                giving = true
                scope.launch { choice() }
            }
            Spacer(Modifier.height(22.dp))
            // Focus starts on the shorter time, so a press too many gives the least.
            Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                KIDS_MORE_MINUTES.forEachIndexed { i, minutes ->
                    val more = pluralStringResource(R.plurals.kids_more_minutes, minutes, minutes)
                    LoungeButton(
                        more,
                        onClick = {
                            once {
                                rest.more(minutes).fold({ say(more) }, { say(it.reason) })
                                onDone()
                            }
                        },
                        focusRequester = back.takeIf { i == 0 },
                    )
                }
            }
            Spacer(Modifier.height(16.dp))
            LoungeButton(
                stringResource(R.string.kids_rest_leave),
                onClick = {
                    once {
                        rest.leave()
                        say(resources.getString(R.string.kids_left))
                        onDone()
                    }
                },
                kind = ButtonKind.Secondary,
            )
            LaunchedEffect(Unit) { back.requestWhenReady() }
            return@PanelCard
        }
        if (forgetting) {
            Text(stringResource(R.string.kids_forgot_body), style = LoungeTheme.typography.body, color = colors.dust, textAlign = TextAlign.Center)
            Spacer(Modifier.height(32.dp))
            // Focus starts on the way back, so OK pressed twice in a row starts nothing.
            Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                LoungeButton(stringResource(R.string.kids_forgot_back), onClick = { forgetting = false }, focusRequester = back)
                LoungeButton(
                    stringResource(R.string.kids_forgot_start),
                    onClick = {
                        scope.launch {
                            resetAt = onForgot()
                            forgetting = false
                        }
                    },
                    kind = ButtonKind.Secondary,
                )
            }
            LaunchedEffect(Unit) { back.requestWhenReady() }
            return@PanelCard
        }
        Text(
            stringResource(
                when {
                    !setting && restChoices != null -> R.string.kids_code_rest_body
                    !setting -> R.string.kids_code_leave_body
                    first == null -> R.string.kids_code_choose_body
                    else -> R.string.kids_code_again_body
                },
            ),
            style = LoungeTheme.typography.body,
            color = colors.dust,
            textAlign = TextAlign.Center,
        )
        Spacer(Modifier.height(28.dp))
        val progress = stringResource(R.string.kids_code_progress, entered.length, KIDS_CODE_LENGTH)
        // The arrows land here whichever way they point, so focus never leaves while a code is entered.
        Row(
            Modifier
                .focusRequester(catcher)
                .onPreviewKeyEvent { e ->
                    val arrow = when (e.key) {
                        Key.DirectionUp -> 'U'
                        Key.DirectionDown -> 'D'
                        Key.DirectionLeft -> 'L'
                        Key.DirectionRight -> 'R'
                        else -> null
                    }
                    when {
                        arrow != null -> {
                            // One press is one arrow however long it is held, so holding one cannot use up the tries.
                            if (e.type == KeyEventType.KeyDown && e.nativeKeyEvent.repeatCount == 0) press(arrow)
                            true
                        }
                        // OK starts the way out for a forgotten code, once a try has missed.
                        (e.key == Key.DirectionCenter || e.key == Key.Enter) && !setting && missed && resetAt == null -> {
                            if (e.type == KeyEventType.KeyUp) forgetting = true
                            true
                        }
                        else -> false
                    }
                }
                .focusable()
                .semantics { contentDescription = progress; liveRegion = LiveRegionMode.Polite },
            horizontalArrangement = Arrangement.spacedBy(20.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            for (i in 0 until KIDS_CODE_LENGTH) {
                val pressed = entered.getOrNull(i)
                Box(
                    Modifier
                        .size(64.dp)
                        .clip(CircleShape)
                        .then(if (pressed != null) Modifier.background(colors.houselight) else Modifier.border(2.dp, colors.dust.copy(alpha = 0.5f), CircleShape)),
                    contentAlignment = Alignment.Center,
                ) {
                    // An arrow of a code being chosen shows for a moment, so the parent sees what they pressed
                    // and the room does not. One being entered never shows.
                    if (pressed != null && setting && i == shown) Text(arrowGlyph(pressed), style = LoungeTheme.typography.title, color = colors.velvet)
                }
            }
        }
        LaunchedEffect(forgetting) { catcher.requestWhenReady() }
        Spacer(Modifier.height(24.dp))
        val left = if (waiting) waitUntil!! - now else 0L
        val line = if (waiting) stringResource(R.string.kids_code_wait, clock(left)) else note
        // Read out to the whole minute, so a screen reader speaks once a minute and not every second.
        val spoken = if (waiting) stringResource(R.string.kids_code_wait, clock((left + 59_999) / 60_000 * 60_000)) else note.orEmpty()
        Text(
            line ?: " ",
            style = LoungeTheme.typography.meta,
            color = colors.houselight,
            textAlign = TextAlign.Center,
            modifier = Modifier.semantics { contentDescription = spoken; liveRegion = LiveRegionMode.Polite },
        )
        resetAt?.takeIf { !setting }?.let {
            Spacer(Modifier.height(8.dp))
            Text(resetNotice(it), style = LoungeTheme.typography.caption, color = colors.dust, textAlign = TextAlign.Center)
        }
        kidsClockLine(status)?.takeIf { !setting }?.let {
            Spacer(Modifier.height(8.dp))
            Text(stringResource(it), style = LoungeTheme.typography.caption, color = colors.houselight, textAlign = TextAlign.Center)
        }
        if (!setting && missed && resetAt == null) {
            Spacer(Modifier.height(8.dp))
            Text(stringResource(R.string.kids_code_forgot_hint), style = LoungeTheme.typography.caption, color = colors.dust)
        }
    }
}

private fun arrowGlyph(arrow: Char): String = when (arrow) {
    'U' -> "↑"
    'D' -> "↓"
    'L' -> "←"
    else -> "→"
}

/** How many more minutes a grown-up can give while Kids mode rests. */
internal val KIDS_MORE_MINUTES = listOf(15, 30)

/** The time each day a parent can choose, in minutes. */
internal val KIDS_DAILY_MINUTES = listOf(30, 45, 60, 90, 120, 180, 240)

/** When bedtime can start, every half hour from six in the evening, in minutes after midnight. */
internal val KIDS_BEDTIME_FROM = (36..45).map { it * 30 }

/** When bedtime can end, every half hour from five in the morning to ten. */
internal val KIDS_BEDTIME_TO = (10..20).map { it * 30 }

/** Where bedtime ends until a parent chooses otherwise. */
internal const val KIDS_MORNING = 7 * 60

/**
 * The choice [by] steps along from [now] in [steps], which wrap round. With [off] there is a
 * choice of none before the first. From a value not among the steps it goes to the next one
 * above or below.
 */
internal fun kidsStep(steps: List<Int>, now: Int?, by: Int, off: Boolean): Int? {
    val all: List<Int?> = (if (off) listOf(null) else emptyList()) + steps
    val at = all.indexOf(now)
    if (at >= 0 || now == null) return all[(at.coerceAtLeast(0) + by).mod(all.size)]
    return if (by > 0) steps.firstOrNull { it > now } ?: all.first() else steps.lastOrNull { it < now } ?: all.last()
}

/** A length of time as a parent chooses it: whole hours in hours, anything else in minutes. */
internal fun kidsLength(resources: Resources, minutes: Int): String =
    if (minutes % 60 == 0) resources.getQuantityString(R.plurals.kids_hours, minutes / 60, minutes / 60)
    else resources.getQuantityString(R.plurals.kids_minutes, minutes, minutes)

/** A time of day given in minutes after midnight, as the TV's clock writes it. */
internal fun kidsTimeOfDay(resources: Resources, minute: Int, is24Hour: Boolean): String =
    Words.clock(resources, LocalTime.of(minute / 60 % 24, minute % 60), is24Hour)

/** A wait as minutes and seconds, "4:05". */
internal fun clock(ms: Long): String {
    val seconds = ((ms + 999) / 1000).coerceAtLeast(0)
    return "%d:%02d".format(seconds / 60, seconds % 60)
}

/** What the Settings list shows of Kids mode: the way into its sheet. */
internal val LocalOpenKids = compositionLocalOf<() -> Unit> { {} }

/** Kids mode in the list Settings opens on. */
@Composable
internal fun KidsSettingsRow(focusRequester: FocusRequester?) {
    SheetRow(
        icon = LoungeIcons.Kids,
        title = stringResource(R.string.kids_title),
        subtitle = stringResource(R.string.kids_row_about),
        subtitleLines = WHOLE,
        onClick = LocalOpenKids.current,
        focusRequester = focusRequester,
    )
}

/** The rows of the Kids mode sheet that open something. */
private enum class KidsRow { Apps, Code, Start, Power }

/**
 * Kids mode in Settings: which apps, the code, and the row that starts it. It says plainly how
 * far the mode can lock the TV, which depends on Power Setup. [onApps] and [onCode] are told
 * whether the Start row leads there, for what is still missing.
 */
@Composable
internal fun KidsSheet(core: CoreClient, power: PowerSetup, held: Boolean?, homeButtonWorks: Boolean, apps: List<Tile>, onApps: (Boolean) -> Unit, onCode: (Boolean) -> Unit, onPowerSetup: () -> Unit, say: (String) -> Unit, firstFocus: FocusRequester, cameFrom: Overlay?) {
    val colors = LoungeTheme.colors
    val scope = rememberCoroutineScope()
    val sounds = LoungeTheme.sounds
    val context = LocalContext.current
    var status by remember { mutableStateOf<KidsStatus?>(null) }
    var isHome by remember { mutableStateOf(true) }
    WhileStarted {
        while (true) {
            status = withContext(Dispatchers.IO) { core.kidsStatus() }
            isHome = isDefaultHome(context)
            delay(1500)
        }
    }
    val locked = power.status.collectAsStateWithLifecycle().value is PowerStatus.Ready
    val buttonsOn = tv.lounge.platform.RemoteButtonKeys.on.collectAsStateWithLifecycle().value
    LaunchedEffect(Unit) { runCatching { power.refresh() } }
    val started = stringResource(R.string.kids_started)
    SheetHeading(stringResource(R.string.kids_title), stringResource(R.string.kids_sheet_subtitle))
    val s = status ?: return
    val chosen = apps.filter { it.id.removePrefix("app:") in s.apps }
    val offersPower = !locked || !isHome
    // Back puts focus on the row that opened what it left, and a code just chosen puts it on the next step.
    val opener = when {
        cameFrom is Overlay.KidsApps && cameFrom.fromStart -> KidsRow.Start
        cameFrom is Overlay.KidsCode -> if (cameFrom.fromStart || (cameFrom.saved && chosen.isNotEmpty())) KidsRow.Start else KidsRow.Code
        cameFrom == Overlay.PowerSetup && offersPower -> KidsRow.Power
        else -> KidsRow.Apps
    }
    fun focusFor(row: KidsRow) = firstFocus.takeIf { row == opener }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        SheetRow(
            icon = LoungeIcons.Apps,
            title = stringResource(R.string.kids_apps_title),
            subtitle = when {
                chosen.isEmpty() -> stringResource(R.string.kids_apps_none)
                chosen.size <= NAMED_APPS -> chosen.joinToString(nameComma(LocalResources.current)) { it.title }
                else -> stringResource(R.string.kids_apps_more, chosen.take(NAMED_APPS).joinToString(nameComma(LocalResources.current)) { it.title }, chosen.size - NAMED_APPS)
            },
            subtitleLines = WHOLE,
            value = chosen.size.takeIf { it > 0 }?.toString(),
            accent = if (chosen.isEmpty()) colors.houselight else colors.dust,
            onClick = { onApps(false) },
            focusRequester = focusFor(KidsRow.Apps),
        )
        SheetRow(
            icon = LoungeIcons.Lock,
            title = stringResource(R.string.kids_code_title),
            subtitle = stringResource(R.string.kids_code_about),
            subtitleLines = WHOLE,
            value = stringResource(if (s.hasCode) R.string.kids_code_set else R.string.kids_code_not_set),
            accent = if (s.hasCode) colors.dust else colors.houselight,
            onClick = { onCode(false) },
            focusRequester = focusFor(KidsRow.Code),
        )
        SheetRow(
            icon = LoungeIcons.Kids,
            title = stringResource(R.string.kids_start_title),
            subtitle = stringResource(
                when {
                    chosen.isEmpty() -> R.string.kids_start_needs_apps
                    !s.hasCode -> R.string.kids_start_needs_code
                    else -> R.string.kids_start_about
                },
            ),
            subtitleLines = WHOLE,
            accent = colors.houselight,
            // What is still missing is one press away, so setting up reads as three steps down the list.
            onClick = {
                sounds?.tick()
                when {
                    chosen.isEmpty() -> onApps(true)
                    !s.hasCode -> onCode(true)
                    else -> scope.launch { withContext(Dispatchers.IO) { core.startKids() }.fold({ say(started) }, { say(it.reason) }) }
                }
            },
            focusRequester = focusFor(KidsRow.Start),
        )
    }
    KidsTimeRows(s, core, say)
    SheetGroup(stringResource(R.string.kids_lock_group))
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        // Apps the mode held and could not let go stay closed until Power Setup is back.
        val stuck = held == true && !s.on && !locked
        Text(
            stringResource(if (stuck) R.string.kids_held_notice else lockStatement(locked, isHome, homeButtonWorks && buttonsOn)),
            style = LoungeTheme.typography.meta,
            color = if (stuck) colors.houselight else colors.dust,
            modifier = Modifier.padding(horizontal = 20.dp),
        )
        if (s.dailyMinutes != null || s.bedtime != null) {
            Text(stringResource(limitStatement(locked)), style = LoungeTheme.typography.meta, color = colors.dust, modifier = Modifier.padding(horizontal = 20.dp))
            OverAppsRow(power, stringResource(R.string.kids_warning_unseen))
        }
        if (offersPower) {
            SheetRow(
                icon = LoungeIcons.Power,
                title = stringResource(if (locked) R.string.kids_home_title else R.string.kids_power_title),
                subtitle = stringResource(if (isHome) R.string.kids_power_about else R.string.kids_home_about),
                subtitleLines = WHOLE,
                onClick = onPowerSetup,
                focusRequester = focusFor(KidsRow.Power),
            )
        }
    }
    SheetFootnote(stringResource(R.string.kids_footnote_phone), stringResource(R.string.kids_footnote_inside), stringResource(R.string.kids_footnote_settings))
}

private const val NAMED_APPS = 3

/**
 * The time each day and bedtime, as rows whose value Left, Right and OK step through. A step shows
 * at once and is kept by the core in the order the steps were made.
 */
@Composable
private fun KidsTimeRows(s: KidsStatus, core: CoreClient, say: (String) -> Unit) {
    val colors = LoungeTheme.colors
    val sounds = LoungeTheme.sounds
    val scope = rememberCoroutineScope()
    val resources = LocalResources.current
    val is24Hour = is24HourClock()
    val off = stringResource(DesignR.string.common_off)
    val writes = remember { Mutex() }
    var daily by remember(s.dailyMinutes) { mutableStateOf(s.dailyMinutes?.toInt()) }
    var bedtime by remember(s.bedtime) { mutableStateOf(s.bedtime) }
    fun keep(write: () -> Result<Unit>) {
        sounds?.tick()
        // Begun at once and seen through, so a step is kept though the sheet is left straight after it.
        scope.launch(start = CoroutineStart.UNDISPATCHED) { withContext(NonCancellable) { writes.withLock { withContext(Dispatchers.IO) { write() } }.onFailure { say(it.reason) } } }
    }
    fun stepDaily(by: Int) {
        val next = kidsStep(KIDS_DAILY_MINUTES, daily, by, off = true)
        daily = next
        keep { core.setKidsDaily(next) }
    }
    fun stepFrom(by: Int) {
        val next = kidsStep(KIDS_BEDTIME_FROM, bedtime?.fromMinute?.toInt(), by, off = true)?.let { KidsBedtime(it.toUInt(), bedtime?.toMinute ?: KIDS_MORNING.toUInt()) }
        bedtime = next
        keep { core.setKidsBedtime(next) }
    }
    fun stepTo(by: Int) {
        val b = bedtime ?: return
        val next = KidsBedtime(b.fromMinute, (kidsStep(KIDS_BEDTIME_TO, b.toMinute.toInt(), by, off = false) ?: return).toUInt())
        bedtime = next
        keep { core.setKidsBedtime(next) }
    }
    SheetGroup(stringResource(R.string.kids_time_group))
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        SheetRow(
            icon = LoungeIcons.Tv,
            title = stringResource(R.string.kids_daily_title),
            subtitle = stringResource(R.string.kids_daily_about, kidsTimeOfDay(resources, KIDS_DAY_TURNS, is24Hour)),
            subtitleLines = WHOLE,
            value = daily?.let { kidsLength(resources, it) } ?: off,
            accent = if (daily != null) colors.houselight else colors.dust,
            onClick = { stepDaily(1) },
            onCycle = { by -> stepDaily(by) },
        )
        val b = bedtime
        SheetRow(
            icon = LoungeIcons.Sleep,
            title = stringResource(R.string.kids_bedtime_title),
            subtitle = stringResource(R.string.kids_bedtime_about),
            subtitleLines = WHOLE,
            value = b?.let { kidsTimeOfDay(resources, it.fromMinute.toInt(), is24Hour) } ?: off,
            accent = if (b != null) colors.houselight else colors.dust,
            onClick = { stepFrom(1) },
            onCycle = { by -> stepFrom(by) },
        )
        if (b != null) {
            SheetRow(
                icon = LoungeIcons.Sleep,
                title = stringResource(R.string.kids_morning_title),
                subtitle = stringResource(R.string.kids_morning_about),
                subtitleLines = WHOLE,
                value = kidsTimeOfDay(resources, b.toMinute.toInt(), is24Hour),
                accent = colors.houselight,
                onClick = { stepTo(1) },
                onCycle = { by -> stepTo(by) },
            )
        }
        kidsClockLine(s)?.let {
            Text(stringResource(it), style = LoungeTheme.typography.meta, color = colors.houselight, modifier = Modifier.padding(horizontal = 20.dp))
        }
    }
}

/** When the core turns the day for Kids mode's time, in minutes after midnight. */
private const val KIDS_DAY_TURNS = 4 * 60

/** What happens when Kids mode's time is up, as the sentence that says so at this lock. */
internal fun limitStatement(locked: Boolean): Int = if (locked) R.string.kids_limits_locked else R.string.kids_limits_open

/**
 * How far Kids mode locks this TV, as the sentence that says so. The way out by the Home button
 * comes first; [homeTaken] when Button presses takes Home on a TV where Lounge is not the home,
 * and a press of Home has been seen to reach it.
 */
internal fun lockStatement(locked: Boolean, isHome: Boolean, homeTaken: Boolean = false): Int = when {
    !isHome && homeTaken -> R.string.kids_lock_home_button
    !isHome -> R.string.kids_lock_not_home
    locked -> R.string.kids_lock_full
    else -> R.string.kids_lock_soft
}

/**
 * Every app on the TV as a row that allows it in Kids mode or takes it out again. A press shows
 * at once and is kept by the core in the order the presses were made.
 */
@Composable
internal fun KidsAppsSheet(core: CoreClient, apps: List<Tile>, say: (String) -> Unit, firstFocus: FocusRequester) {
    val colors = LoungeTheme.colors
    val scope = rememberCoroutineScope()
    val sounds = LoungeTheme.sounds
    val writes = remember { Mutex() }
    // What is shown follows each press at once. What the TV is known to hold changes only when a
    // save is kept, and an app is shown by that again once none of its presses is still waiting.
    var allowed by remember { mutableStateOf<List<String>?>(null) }
    val held = remember { HashSet<String>() }
    val waiting = remember { HashMap<String, Int>() }
    LaunchedEffect(Unit) {
        val apps = withContext(Dispatchers.IO) { core.kidsStatus().apps }
        held += apps
        allowed = apps
    }
    SheetHeading(stringResource(R.string.kids_apps_sheet_title), stringResource(R.string.kids_apps_sheet_subtitle))
    val now = allowed ?: return
    val yes = stringResource(R.string.kids_app_allowed)
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        apps.forEachIndexed { i, app ->
            val pkg = app.id.removePrefix("app:")
            val on = pkg in now
            SheetRow(
                icon = null,
                title = app.title,
                leading = { AppIcon(pkg, app.iconPath) },
                value = yes.takeIf { on },
                accent = if (on) colors.signal else colors.dust,
                onClick = {
                    sounds?.tick()
                    // By the list as it is at the press, which a quick second press finds changed.
                    val shown = allowed.orEmpty()
                    val allow = pkg !in shown
                    allowed = if (allow) shown + pkg else shown - pkg
                    waiting[pkg] = (waiting[pkg] ?: 0) + 1
                    // Begun at once and seen through, so a press is kept though the sheet is left
                    // straight after it. The core changes the one app in the list it holds.
                    scope.launch(start = CoroutineStart.UNDISPATCHED) {
                        withContext(NonCancellable) {
                            writes.withLock { withContext(Dispatchers.IO) { core.allowKidsApp(pkg, allow) } }
                                .onSuccess { if (allow) held += pkg else held -= pkg }
                                .onFailure { say(it.reason) }
                            val left = (waiting[pkg] ?: 1) - 1
                            if (left > 0) {
                                waiting[pkg] = left
                            } else {
                                waiting -= pkg
                                allowed = allowed.orEmpty().let { last -> if (pkg in held) (last - pkg) + pkg else last - pkg }
                            }
                        }
                    }
                },
                focusRequester = firstFocus.takeIf { i == 0 },
            )
        }
    }
}
