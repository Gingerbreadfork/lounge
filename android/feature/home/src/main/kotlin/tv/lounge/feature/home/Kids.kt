package tv.lounge.feature.home

import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.provider.Settings
import android.text.format.DateFormat
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.tv.material3.Icon
import androidx.tv.material3.Text
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import tv.lounge.core.CoreClient
import tv.lounge.core.HomeSnapshot
import tv.lounge.core.KidsLeave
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
import tv.lounge.design.sounds
import tv.lounge.platform.Prefs
import tv.lounge.power.PowerSetup
import tv.lounge.power.PowerStatus
import java.time.Instant
import java.time.ZoneId
import java.time.format.TextStyle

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

/**
 * Holds every app Kids mode does not allow closed while the mode is on, and lets them go when it
 * ends. It runs for as long as the app does, so it follows a change made from a phone while
 * another app is on the screen.
 */
class KidsLock(private val context: Context, private val power: PowerSetup, private val prefs: Prefs) {
    suspend fun follow(snapshots: Flow<HomeSnapshot>) {
        val allowed = snapshots.map { if (it.kids) allowedPackages(it.allApps) else null }.distinctUntilChanged()
        val ready = power.status.map { it is PowerStatus.Ready }.distinctUntilChanged()
        combine(allowed, ready) { apps, connected -> apps to connected }.collectLatest { (apps, connected) ->
            withContext(Dispatchers.IO) { if (apps != null) hold(apps, connected) else release(connected) }
        }
    }

    private fun suspended(packageName: String): Boolean = isSuspended(context, packageName)

    private suspend fun hold(allowed: List<String>, connected: Boolean) {
        if (!connected) {
            // A connection made before comes back by itself after a restart, once it is asked for.
            while (power.hasKey || power.shizukuInstalled) {
                runCatching { power.refresh() }
                delay(HELD_CHECK_MS)
            }
            return
        }
        prefs.setKidsHeld(true)
        val never = neverHeld(context)
        // What Android will not hold is asked for once and then left alone.
        val refused = HashSet<String>()
        // Looked at again now and then, so a newly installed app is held and a failed try is made again.
        while (true) {
            val free = allowed.filter(::suspended)
            if (free.isNotEmpty()) runCatching { power.hold(free, false) }
            val open = toHold(launchable(context), allowed.toSet(), never).filter { it !in refused && !suspended(it) }
            if (open.isNotEmpty() && runCatching { power.hold(open, true) }.isSuccess) {
                val (taken, not) = open.partition(::suspended)
                refused += not
                // Kept on record, so an app someone else holds closed is not let go with these.
                if (taken.isNotEmpty()) prefs.addKidsHeld(taken)
            }
            delay(HELD_CHECK_MS)
        }
    }

    private suspend fun release(connected: Boolean) {
        val kept = prefs.all.first()
        val held = kept.kidsHeld
        if (held == false || (held == null && !connected)) return
        // With no list on record, as after Lounge's storage was cleared, any held app may be one of its own.
        val ours = kept.kidsHeldApps.ifEmpty { launchable(context).toSet() }
        var tries = 0
        while (true) {
            val still = ours.filter(::suspended)
            if (still.isEmpty()) break
            // One that stays held after a few tries is held by something else, and is left to it.
            if (runCatching { power.hold(still, false) }.isSuccess && ++tries >= RELEASE_TRIES) break
            delay(if (tries == 0) HELD_CHECK_MS else RELEASE_AGAIN_MS)
        }
        prefs.setKidsHeld(false)
    }
}

/**
 * Kids mode over the home: it closes what a grown-up had open as the mode starts, keeps the top
 * bar told of a reset under way, and shows the panel that takes the code.
 */
@Composable
internal fun KidsLayer(state: HomeState, snapshot: HomeSnapshot, core: CoreClient, say: (String) -> Unit, onClose: () -> Unit) {
    val kids = snapshot.kids
    LaunchedEffect(kids) {
        if (kids && state.overlay.inKidsMode() != state.overlay) {
            state.sheetTrail.clear()
            state.sheetLeft = null
            // The button that opened Settings is the way out of the mode now, so focus goes to the home.
            state.opener = null
            onClose()
        }
        state.readAsk(core)
    }
    // Asked for now and then while the mode is on, which is also what ends it once a reset is due,
    // and again as the code panel closes, where a reset starts.
    val asked = state.overlay is Overlay.KidsCode
    LaunchedEffect(kids, asked) {
        while (kids) {
            state.kidsEndsAt = withContext(Dispatchers.IO) { core.kidsStatus().resetAtMs }
            delay(RESET_CHECK_MS)
        }
        state.kidsEndsAt = null
    }
    Presence(state.overlay as? Overlay.KidsCode) { panel, visibleState ->
        val status by produceState<KidsStatus?>(null) { value = withContext(Dispatchers.IO) { core.kidsStatus() } }
        KidsCodePanel(
            setting = panel.setting,
            visibleState = visibleState,
            status = status,
            onLeave = { code -> withContext(Dispatchers.IO) { core.leaveKids(code) } },
            onSet = { code -> withContext(Dispatchers.IO) { core.setKidsCode(code) } },
            onForgot = { withContext(Dispatchers.IO) { core.forgotKidsCode() }.resetAtMs },
            say = say,
            onDone = {
                // A code is chosen from the sheet in Settings, and leads back to it.
                if (panel.setting && !state.kids) {
                    state.sheetLeft = panel
                    state.overlay = Overlay.Kids
                } else {
                    onClose()
                }
            },
        )
    }
}

private const val HELD_CHECK_MS = 30_000L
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
    val locale = LocalResources.current.configuration.locales[0]
    val at = Instant.ofEpochMilli(atMs).atZone(ZoneId.systemDefault())
    return stringResource(words, at.dayOfWeek.getDisplayName(TextStyle.FULL, locale), DateFormat.getTimeFormat(context).format(java.util.Date(atMs)))
}

/**
 * The panel that takes four arrow presses. To leave Kids mode they are the code, shown only as
 * dots. With [setting] they are a new code, shown as arrows and asked for twice. [status] is how
 * the mode stood as the panel opened, once known.
 */
@Composable
internal fun KidsCodePanel(
    setting: Boolean,
    visibleState: MutableTransitionState<Boolean>,
    status: KidsStatus?,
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
        scope.launch {
            val left = onLeave(code)
            checking = false
            entered = ""
            when (left) {
                KidsLeave.Left -> {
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
                            if (e.type == KeyEventType.KeyDown) press(arrow)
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

/**
 * Kids mode in Settings: which apps, the code, and the row that starts it. It says plainly how
 * far the mode can lock the TV, which depends on Power Setup.
 */
@Composable
internal fun KidsSheet(core: CoreClient, power: PowerSetup, held: Boolean?, homeButtonWorks: Boolean, apps: List<Tile>, onApps: () -> Unit, onCode: () -> Unit, onPowerSetup: () -> Unit, say: (String) -> Unit, firstFocus: FocusRequester, cameFrom: Overlay?) {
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
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        SheetRow(
            icon = LoungeIcons.Apps,
            title = stringResource(R.string.kids_apps_title),
            subtitle = when {
                chosen.isEmpty() -> stringResource(R.string.kids_apps_none)
                chosen.size <= NAMED_APPS -> chosen.joinToString(", ") { it.title }
                else -> stringResource(R.string.kids_apps_more, chosen.take(NAMED_APPS).joinToString(", ") { it.title }, chosen.size - NAMED_APPS)
            },
            subtitleLines = WHOLE,
            value = chosen.size.takeIf { it > 0 }?.toString(),
            accent = if (chosen.isEmpty()) colors.houselight else colors.dust,
            onClick = onApps,
            focusRequester = firstFocus.takeIf { cameFrom !is Overlay.KidsCode },
        )
        val ready = chosen.isNotEmpty() && s.hasCode
        SheetRow(
            icon = LoungeIcons.Lock,
            title = stringResource(R.string.kids_code_title),
            subtitle = stringResource(R.string.kids_code_about),
            subtitleLines = WHOLE,
            value = stringResource(if (s.hasCode) R.string.kids_code_set else R.string.kids_code_not_set),
            accent = if (s.hasCode) colors.dust else colors.houselight,
            onClick = onCode,
            focusRequester = firstFocus.takeIf { cameFrom is Overlay.KidsCode && !ready },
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
                    chosen.isEmpty() -> onApps()
                    !s.hasCode -> onCode()
                    else -> scope.launch { withContext(Dispatchers.IO) { core.startKids() }.fold({ say(started) }, { say(it.reason) }) }
                }
            },
            focusRequester = firstFocus.takeIf { cameFrom is Overlay.KidsCode && ready },
        )
    }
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
        if (!locked || !isHome) {
            SheetRow(
                icon = LoungeIcons.Power,
                title = stringResource(if (locked) R.string.kids_home_title else R.string.kids_power_title),
                subtitle = stringResource(if (isHome) R.string.kids_power_about else R.string.kids_home_about),
                subtitleLines = WHOLE,
                onClick = onPowerSetup,
            )
        }
    }
    SheetFootnote(stringResource(R.string.kids_footnote_phone), stringResource(R.string.kids_footnote_inside), stringResource(R.string.kids_footnote_settings))
}

private const val NAMED_APPS = 3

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

/** Every app on the TV as a row that allows it in Kids mode or takes it out again. */
@Composable
internal fun KidsAppsSheet(core: CoreClient, apps: List<Tile>, firstFocus: FocusRequester) {
    val colors = LoungeTheme.colors
    val scope = rememberCoroutineScope()
    val sounds = LoungeTheme.sounds
    var allowed by remember { mutableStateOf<List<String>?>(null) }
    LaunchedEffect(Unit) { allowed = withContext(Dispatchers.IO) { core.kidsStatus().apps } }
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
                    val next = if (on) now - pkg else now + pkg
                    allowed = next
                    scope.launch { withContext(Dispatchers.IO) { core.setKidsApps(next) } }
                },
                focusRequester = firstFocus.takeIf { i == 0 },
            )
        }
    }
}
