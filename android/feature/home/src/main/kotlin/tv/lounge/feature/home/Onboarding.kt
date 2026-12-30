package tv.lounge.feature.home

import android.app.AppOpsManager
import android.content.Context
import android.os.Process
import androidx.annotation.StringRes
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.foundation.layout.widthIn
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.tv.material3.Icon
import androidx.tv.material3.Text
import coil3.compose.AsyncImage
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import tv.lounge.core.CoreClient
import tv.lounge.core.HomeSnapshot
import tv.lounge.core.PairingInfo
import tv.lounge.design.ButtonKind
import tv.lounge.design.Dimens
import tv.lounge.design.LoungeButton
import tv.lounge.design.LoungeColors
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.R as DesignR
import tv.lounge.design.SpillMask
import tv.lounge.design.drawSpill
import tv.lounge.design.lightGlow
import tv.lounge.platform.HomeButton
import tv.lounge.platform.HomeStanding
import tv.lounge.platform.Prefs
import tv.lounge.platform.RemoteButtonKeys
import tv.lounge.power.PowerAction
import tv.lounge.power.PowerSetup
import tv.lounge.power.PowerStatus
import tv.lounge.power.PrivilegedException
import tv.lounge.feature.home.phone.companionStartProblem
import tv.lounge.feature.home.phone.livePairing
import tv.lounge.feature.home.phone.pairingProblem
import tv.lounge.feature.home.settings.Access
import tv.lounge.feature.home.settings.AccessRow
import tv.lounge.feature.home.settings.SettingsGlyphs
import tv.lounge.feature.home.settings.HomeNetworkRow
import tv.lounge.feature.home.settings.rememberAccessAsker
import tv.lounge.feature.home.sheets.SheetRow
import tv.lounge.feature.home.sheets.WHOLE
import tv.lounge.feature.home.tv.DEBUGGING_STAYS_ON
import tv.lounge.feature.home.tv.DebuggingHowTo
import tv.lounge.feature.home.tv.hasDeveloperOptions
import tv.lounge.feature.home.tv.label
import tv.lounge.feature.home.tv.openDeveloperOptions

private const val STEPS = 5

/** Why Lounge did not become the home screen: Power Setup's own reason, or none when Android left things as they were. */
private class HomeFailure(val reason: String?)

/**
 * Setup: five full-screen steps, one question each, with a row of dots for progress (DESIGN.md
 * §5.5). Back goes to the previous step, and from the first it leaves, except on a first run, where
 * setup stays up. Focus lands on the first thing still to decide, and on Next once there is none.
 */
@Composable
fun OnboardingScreen(
    core: CoreClient,
    prefs: Prefs,
    uiPrefs: Prefs.UiPrefs,
    power: PowerSetup,
    visibleState: MutableTransitionState<Boolean>,
    /** Whether the guide to becoming the home, or a sheet it led to, is open over the steps. */
    covered: Boolean,
    say: (String) -> Unit,
    /** Opens the guide with every way to become the home. */
    onHomeWays: () -> Unit,
    onDone: () -> Unit,
) {
    val colors = LoungeTheme.colors
    val motion = LoungeTheme.motion
    val context = LocalContext.current
    val snapshot by core.snapshots.collectAsStateWithLifecycle()
    val firstRun = !uiPrefs.onboardingDone
    var step by remember { mutableIntStateOf(if (firstRun) uiPrefs.onboardingStep.coerceIn(0, STEPS - 1) else 0) }
    val primaryFocus = remember { FocusRequester() }
    // One per step, since the step leaving is still composed while the next one takes focus.
    val choiceFocus = remember { List(STEPS) { FocusRequester() } }
    // The preview starts in the theme in use, which may be one of the person's own.
    var previewTheme by remember { mutableStateOf(uiPrefs.palette()) }
    val away = covered || !visibleState.targetState
    val rise = with(androidx.compose.ui.platform.LocalDensity.current) { 10.dp.roundToPx() }

    var isHome by remember { mutableStateOf(isDefaultHome(context)) }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { isHome = isDefaultHome(context) }
    // Commands begun on an earlier screen may still be making Lounge the home.
    LaunchedEffect(power) { power.ran.collect { isHome = isDefaultHome(context) } }
    val buttonsOn by RemoteButtonKeys.on.collectAsStateWithLifecycle()
    val homeButton = HomeButton.standing(uiPrefs.homeButton, uiPrefs.homeButtonSeen, isHome, buttonsOn)
    // Whether the guide was opened from the step on screen, so Back from it returns to the row that opened it.
    var askedWays by remember { mutableStateOf(false) }

    LaunchedEffect(step) {
        if (firstRun) prefs.setOnboardingStep(step)
        askedWays = false
    }
    suspend fun land() {
        if (!choiceFocus[step].requestWhenReady(6)) primaryFocus.requestWhenReady()
    }
    LaunchedEffect(step, covered) {
        if (covered) return@LaunchedEffect
        isHome = isDefaultHome(context)
        delay(80)
        land()
    }
    // A row can leave with focus on it, when what it offered is done meanwhile.
    var hasFocus by remember { mutableStateOf(true) }
    LaunchedEffect(hasFocus, away) {
        if (hasFocus || away) return@LaunchedEffect
        delay(80)
        land()
    }

    fun next() {
        if (step < STEPS - 1) step++ else onDone()
    }

    AnimatedVisibility(visibleState, enter = fadeIn(motion.curtain()), exit = fadeOut(motion.settle())) {
        Box(
            Modifier
                .fillMaxSize()
                .background(colors.velvet)
                .onPreviewKeyEvent { e ->
                    // Both halves of Back are taken: left alone, the press would clear focus.
                    if (!e.isBack()) return@onPreviewKeyEvent false
                    if (e.type == KeyEventType.KeyUp) {
                        // On first boot a reflexive Back on the first step must not skip setup for good.
                        if (step > 0) step-- else if (uiPrefs.onboardingDone) onDone()
                    }
                    true
                }
                .onFocusChanged { hasFocus = it.hasFocus }
                .focusProperties { canFocus = !away }
                .trapFocus(away)
                .focusGroup(),
        ) {
            Row(Modifier.fillMaxSize().padding(horizontal = Dimens.safeX, vertical = Dimens.safeY)) {
                Column(Modifier.width(820.dp).fillMaxHeight()) {
                    // The step has what the buttons leave, and the air over it gives way first,
                    // so large text or a long translation never pushes Next off the screen.
                    Column(Modifier.weight(1f)) {
                        Spacer(Modifier.weight(1f, fill = false).height(72.dp))
                        AnimatedContent(
                            targetState = step,
                            transitionSpec = {
                                val forward = targetState > initialState
                                (fadeIn(motion.curtain()) + slideInVertically(motion.curtain()) { if (forward) rise else -rise })
                                    .togetherWith(fadeOut(motion.settle()))
                            },
                            label = "onboardingStep",
                        ) { s ->
                            Column {
                                when (s) {
                                    0 -> StepLook(prefs, uiPrefs, choiceFocus[0], onPreview = { previewTheme = it.palette() }, onChosen = { runCatching { primaryFocus.requestFocus() } })
                                    1 -> StepAccess(core, choiceFocus[1], say, onPowerSetup = { step = 2 })
                                    2 -> StepPower(power, isHome, homeButton, choiceFocus[2], waysFirst = askedWays, say, onHomeChanged = { isHome = isDefaultHome(context) }, onHomeWays = { askedWays = true; onHomeWays() })
                                    3 -> StepPhone(core, prefs, uiPrefs, choiceFocus[3], say, onPowerSetup = { step = 2 })
                                    else -> StepDone(
                                        homeComesHere = isHome || homeButton == HomeStanding.Works,
                                        showGuide = (snapshot.rows + snapshot.hiddenRows).any { it.id == "live" },
                                        showTvControls = power.hasTvControls && uiPrefs.showTvControls,
                                    )
                                }
                            }
                        }
                    }
                    Column {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                            LoungeButton(
                                label = when (step) {
                                    STEPS - 1 -> stringResource(R.string.onboarding_start)
                                    else -> stringResource(R.string.onboarding_next)
                                },
                                onClick = { next() },
                                focusRequester = primaryFocus,
                            )
                            if (step in 1 until STEPS - 1) {
                                LoungeButton(label = stringResource(R.string.onboarding_skip), onClick = { next() }, kind = ButtonKind.Secondary)
                            }
                        }
                        Spacer(Modifier.height(28.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                            repeat(STEPS) { i ->
                                val width = animateDpAsState(if (i == step) 24.dp else 8.dp, motion.settle(), label = "stepDot")
                                Box(
                                    Modifier
                                        .width(width.value)
                                        .height(8.dp)
                                        .clip(RoundedCornerShape(4.dp))
                                        .background(if (i == step) colors.houselight else colors.curtainEdge),
                                )
                            }
                        }
                    }
                }
                Spacer(Modifier.width(64.dp))
                Box(Modifier.weight(1f).fillMaxHeight(), contentAlignment = Alignment.Center) {
                    AnimatedContent(
                        targetState = step,
                        transitionSpec = { fadeIn(motion.curtain()).togetherWith(fadeOut(motion.settle())) },
                        label = "onboardingArt",
                    ) { s ->
                        when (s) {
                            0 -> ThemePreview(previewTheme, snapshot)
                            3 -> PhoneArt(core, uiPrefs)
                            else -> Lamp(
                                when (s) {
                                    1 -> LoungeIcons.Play
                                    2 -> LoungeIcons.Power
                                    else -> LoungeIcons.Search
                                },
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun Heading(title: String, body: String) {
    val colors = LoungeTheme.colors
    // A heading and a live region: TalkBack says it as each step comes up.
    Text(title, style = LoungeTheme.typography.displayL, color = colors.limelight, modifier = Modifier.semantics { heading(); liveRegion = LiveRegionMode.Polite })
    Spacer(Modifier.height(18.dp))
    Text(body, style = LoungeTheme.typography.meta, color = colors.dust)
    Spacer(Modifier.height(36.dp))
}

/** A 12 px houselight dot when chosen, an empty dust ring otherwise. */
@Composable
private fun ChoiceDot(selected: Boolean) {
    val colors = LoungeTheme.colors
    Box(
        Modifier
            .size(12.dp)
            .clip(CircleShape)
            .then(if (selected) Modifier.background(colors.houselight) else Modifier.border(1.5.dp, colors.dust, CircleShape)),
    )
}

@Composable
internal fun StepLook(prefs: Prefs, uiPrefs: Prefs.UiPrefs, choiceFocus: FocusRequester, onPreview: (Prefs.Theme) -> Unit, onChosen: () -> Unit) {
    val scope = rememberCoroutineScope()
    Heading(stringResource(R.string.onboarding_look_title), stringResource(R.string.onboarding_look_body))
    // The rooms two to a row, so the grid and the live preview share the screen.
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Prefs.Theme.entries.chunked(2).forEach { pair ->
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                pair.forEach { theme ->
                    // With a theme of the person's own in use, none of these is the one chosen.
                    val selected = uiPrefs.ownTheme == null && uiPrefs.theme == theme
                    SheetRow(
                        icon = null,
                        title = stringResource(theme.title),
                        subtitle = stringResource(theme.tagline),
                        height = 72.dp,
                        // The choice is made, so focus goes on to Next.
                        onClick = { scope.launch { prefs.setTheme(theme) }; onChosen() },
                        focusRequester = if (selected) choiceFocus else null,
                        leading = { ChoiceDot(selected) },
                        modifier = Modifier.weight(1f).onFocusChanged { if (it.isFocused) onPreview(theme) }.semantics { this.selected = selected },
                    )
                }
            }
        }
    }
    if (rememberControllerConnected()) {
        Spacer(Modifier.height(18.dp))
        Text(
            stringResource(R.string.onboarding_look_controller),
            style = LoungeTheme.typography.caption,
            color = LoungeTheme.colors.dust,
        )
    }
}

/**
 * The right-hand panel on the first step: a 560 × 315 miniature of the home screen in the focused
 * theme, crossfading over `curtain` as focus moves. It is the Stage at that scale (DESIGN.md
 * §5.1): the playbill's lines on the left, the picture on the right, and the strip of six below.
 */
@Composable
internal fun ThemePreview(palette: LoungeColors, snapshot: HomeSnapshot) {
    val motion = LoungeTheme.motion
    val velvet = androidx.compose.animation.animateColorAsState(palette.velvet, motion.curtain(), label = "previewVelvet")
    val curtain = androidx.compose.animation.animateColorAsState(palette.curtain, motion.curtain(), label = "previewCurtain")
    val edge = androidx.compose.animation.animateColorAsState(palette.curtainEdge, motion.curtain(), label = "previewEdge")
    val art = snapshot.stage.spotlights.mapNotNull { it.artworkPath }
    Box(
        Modifier
            .size(560.dp, 315.dp)
            .clip(RoundedCornerShape(20.dp))
            .drawBehind {
                drawRect(velvet.value)
                // The picture's light falls leftward onto the words, as on the Stage.
                drawSpill(SpillMask.soft, Offset(size.width * 0.42f, size.height * 0.42f), size.width * 0.42f, size.height * 0.5f, palette.houselight, 0.22f * palette.spillScale)
            }
            .border(1.dp, edge.value, RoundedCornerShape(20.dp)),
    ) {
        Box(Modifier.offset(28.dp, 21.dp).size(46.dp, 8.dp).clip(RoundedCornerShape(4.dp)).background(palette.limelight))
        Text("9:41", style = LoungeTheme.typography.caption, color = palette.limelight, modifier = Modifier.align(Alignment.TopEnd).padding(top = 15.dp, end = 28.dp))
        Column(Modifier.offset(28.dp, 122.dp)) {
            Box(Modifier.width(72.dp).height(6.dp).clip(RoundedCornerShape(3.dp)).background(palette.dust))
            Spacer(Modifier.height(10.dp))
            Box(Modifier.width(140.dp).height(12.dp).clip(RoundedCornerShape(6.dp)).background(palette.limelight))
            Spacer(Modifier.height(10.dp))
            Box(Modifier.width(96.dp).height(8.dp).clip(RoundedCornerShape(4.dp)).background(palette.dust))
            Spacer(Modifier.height(16.dp))
            Box(Modifier.width(72.dp).height(20.dp).clip(RoundedCornerShape(10.dp)).background(palette.houselight))
        }
        Box(
            Modifier
                .offset(205.dp, 40.dp)
                .size(327.dp, 184.dp)
                .lightGlow(palette.houselight, 0.26f * palette.spillScale, cornerRadius = 6.dp)
                .clip(RoundedCornerShape(6.dp))
                .background(curtain.value),
        ) {
            art.firstOrNull()?.let { AsyncImage(model = it, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize()) }
        }
        Row(Modifier.offset(28.dp, 240.dp), horizontalArrangement = Arrangement.spacedBy(7.dp)) {
            repeat(6) { i ->
                Box(Modifier.size(68.dp, 38.dp).clip(RoundedCornerShape(4.dp)).background(curtain.value)) {
                    art.getOrNull(i)?.let { AsyncImage(model = it, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize()) }
                }
            }
        }
    }
}

@Composable
private fun StepAccess(core: CoreClient, choiceFocus: FocusRequester, say: (String) -> Unit, onPowerSetup: () -> Unit) {
    val colors = LoungeTheme.colors
    val scope = rememberCoroutineScope()
    // The request waits on the core, which may still be loading, so it runs off the main thread.
    val access = rememberAccessAsker(
        requestDialog = { name -> scope.launch { withContext(Dispatchers.IO) { core.perform("permission:$name") } } },
        say = say,
        onPowerSetup = onPowerSetup,
    )
    Heading(stringResource(R.string.onboarding_access_title), stringResource(R.string.onboarding_access_body))
    val first = Access.asked.firstOrNull { !access.isOn(it) }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Access.asked.forEach { a -> AccessRow(a, access, focusRequester = if (a == first) choiceFocus else null) }
    }
    Spacer(Modifier.height(20.dp))
    Text(stringResource(R.string.onboarding_access_power), style = LoungeTheme.typography.caption, color = colors.dust)
}

/**
 * Making Lounge what Home opens, through Power Setup once that is connected and through the guide
 * to the other ways until then. [homeButton] is how it stands with Button presses taking Home
 * instead, and [waysFirst] puts focus on the row that opened the guide.
 */
@Composable
private fun StepPower(
    power: PowerSetup,
    isHome: Boolean,
    homeButton: HomeStanding,
    choiceFocus: FocusRequester,
    waysFirst: Boolean,
    say: (String) -> Unit,
    onHomeChanged: () -> Unit,
    onHomeWays: () -> Unit,
) {
    val colors = LoungeTheme.colors
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val status by power.status.collectAsStateWithLifecycle()
    var pairing by remember { mutableStateOf(false) }
    var working by remember { mutableStateOf(false) }
    var homeFailed by remember { mutableStateOf<HomeFailure?>(null) }
    val failed = homeFailed
    val ready = status is PowerStatus.Ready
    val debuggingOff = (status as? PowerStatus.Unavailable)?.debuggingOff == true
    // A press of Home that opened Lounge settles the step as well as being the home does.
    val opensHere = !isHome && homeButton == HomeStanding.Works
    val awaitsPress = homeButton == HomeStanding.NotSeen
    val canConnect = remember { hasDeveloperOptions(context) } || !debuggingOff
    val homeRowFirst = ready || waysFirst || awaitsPress || !canConnect
    // Until Power Setup is connected, the home row says how Home stands and opens the guide.
    val homeOpens = !ready && (opensHere || awaitsPress)
    val takeHome by produceState(emptyList<PowerAction>(), isHome) { value = withContext(Dispatchers.IO) { power.takeHome() } }
    val first by produceState(emptyList<String>(), isHome) { value = withContext(Dispatchers.IO) { power.homesFirst().map { it.label } } }

    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { scope.launch { power.refresh() } }
    // The approval prompt is a system dialog over this screen, so poll while it is up.
    WhileStarted(status) {
        if (status == PowerStatus.WaitingForApproval) {
            while (true) {
                delay(3_000)
                if (!pairing) power.refresh()
            }
        }
    }

    Heading(
        stringResource(R.string.onboarding_power_title),
        stringResource(
            when {
                isHome -> R.string.onboarding_power_body_done
                opensHere -> R.string.remote_buttons_home_works
                else -> R.string.onboarding_power_body
            },
        ),
    )
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        SheetRow(
            icon = LoungeIcons.Power,
            title = stringResource(
                when (status) {
                    is PowerStatus.Ready -> R.string.onboarding_power_connected
                    PowerStatus.WaitingForApproval -> R.string.onboarding_power_waiting
                    is PowerStatus.Unavailable -> R.string.onboarding_power_debugging_first
                    else -> R.string.onboarding_power_connect
                },
            ),
            subtitle = (status as? PowerStatus.Failed)?.reason,
            subtitleLines = WHOLE,
            value = stringResource(
                when (status) {
                    is PowerStatus.Ready -> R.string.onboarding_power_by_usb_debugging
                    PowerStatus.WaitingForApproval -> R.string.onboarding_power_look_at_prompt
                    is PowerStatus.Unavailable -> R.string.onboarding_power_open_developer_options
                    else -> if (pairing) R.string.onboarding_power_connecting else R.string.onboarding_power_asks_once
                },
            ),
            accent = if (ready) colors.signal else colors.houselight,
            onClick = {
                when (status) {
                    is PowerStatus.Ready, PowerStatus.WaitingForApproval -> Unit
                    is PowerStatus.Unavailable -> openDeveloperOptions(context, say)
                    else -> if (!pairing) {
                        pairing = true
                        scope.launch { power.pair(); pairing = false }
                    }
                }
            },
            focusRequester = if (!opensHere && !homeRowFirst) choiceFocus else null,
        )
        SheetRow(
            icon = SettingsGlyphs.Home,
            title = stringResource(if (homeOpens) R.string.remote_buttons_home_title else R.string.onboarding_home_title),
            subtitle = when {
                isHome || opensHere && !ready -> null
                homeOpens -> stringResource(R.string.remote_buttons_home_unseen)
                failed != null -> failed.reason ?: stringResource(R.string.sheets_home_not_taken)
                debuggingOff || status is PowerStatus.Failed -> stringResource(R.string.onboarding_home_without_debugging)
                else -> null
            },
            subtitleLines = WHOLE,
            value = stringResource(
                when {
                    isHome -> R.string.onboarding_home_done
                    working -> R.string.onboarding_home_working
                    homeOpens -> DesignR.string.common_on
                    !ready -> R.string.onboarding_home_other_ways
                    failed != null -> R.string.onboarding_home_failed
                    else -> R.string.onboarding_home_do
                },
            ),
            accent = when {
                isHome || opensHere && !ready -> colors.signal
                failed != null && ready -> colors.ember
                ready || !canConnect -> colors.houselight
                else -> colors.dust
            },
            onClick = {
                when {
                    isHome || working -> Unit
                    !ready -> onHomeWays()
                    else -> {
                        working = true
                        homeFailed = null
                        scope.launch {
                            homeFailed = try {
                                // Android may put a new home over this one before the last command has run.
                                power.finish { power.runAll(takeHome.ifEmpty { listOf(power.homeRole) }) }
                                if (isDefaultHome(context)) null else HomeFailure(null)
                            } catch (e: PrivilegedException) {
                                HomeFailure(e.message)
                            }
                            onHomeChanged()
                            working = false
                        }
                    }
                }
            },
            focusRequester = if (!isHome && !opensHere && homeRowFirst) choiceFocus else null,
        )
        if (failed != null && !isHome) {
            SheetRow(icon = SettingsGlyphs.Remote, title = stringResource(R.string.onboarding_home_other_ways), onClick = onHomeWays)
        }
    }
    Spacer(Modifier.height(20.dp))
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        if (debuggingOff) DebuggingHowTo()
        if (!ready) Text(stringResource(DEBUGGING_STAYS_ON), style = LoungeTheme.typography.caption, color = colors.dust)
        // What becoming the home does to the TV's own, once Power Setup is near enough to do it.
        if (isHome || ready || !debuggingOff && !opensHere) {
            Text(
                if (!isHome && first.isNotEmpty()) {
                    val names = first.reduce { said, next -> stringResource(R.string.onboarding_power_homes_and, said, next) }
                    pluralStringResource(R.plurals.onboarding_power_homes_off, first.size, names)
                } else {
                    stringResource(R.string.onboarding_power_home_stays)
                },
                style = LoungeTheme.typography.caption,
                color = colors.dust,
            )
        }
    }
}

@Composable
private fun StepPhone(core: CoreClient, prefs: Prefs, uiPrefs: Prefs.UiPrefs, choiceFocus: FocusRequester, say: (String) -> Unit, onPowerSetup: () -> Unit) {
    val colors = LoungeTheme.colors
    val scope = rememberCoroutineScope()
    val on = uiPrefs.companionEnabled
    Heading(
        stringResource(R.string.onboarding_phone_title),
        stringResource(if (on) R.string.onboarding_phone_body_on else R.string.onboarding_phone_body_off),
    )
    SheetRow(
        icon = LoungeIcons.Phone,
        title = stringResource(DesignR.string.common_phone_companion),
        value = stringResource(if (on) DesignR.string.common_on else DesignR.string.common_off),
        accent = if (on) colors.signal else colors.dust,
        onClick = {
            scope.launch {
                prefs.setCompanionEnabled(!on)
                // Off stops the server too, as Settings does.
                if (on) withContext(Dispatchers.IO) { core.stopCompanion() }
            }
        },
        focusRequester = if (!on) choiceFocus else null,
    )
    HomeNetworkRow(needs = on, core, say, onPowerSetup)
    Spacer(Modifier.height(20.dp))
    Text(stringResource(R.string.onboarding_phone_footnote), style = LoungeTheme.typography.caption, color = colors.dust)
}

/** What Up from the Stage reaches on this TV: the top bar's buttons as it has them, in their order. */
@StringRes
internal fun topBarWords(showGuide: Boolean, showTvControls: Boolean): Int = when {
    showGuide && showTvControls -> R.string.onboarding_done_reach_guide_controls
    showGuide -> R.string.onboarding_done_reach_guide
    showTvControls -> R.string.onboarding_done_reach_controls
    else -> R.string.onboarding_done_reach
}

/** [homeComesHere] is whether Home is known to open Lounge on this TV; without it, Lounge is among the TV's apps. */
@Composable
private fun StepDone(homeComesHere: Boolean, showGuide: Boolean, showTvControls: Boolean) {
    val colors = LoungeTheme.colors
    Heading(stringResource(R.string.onboarding_done_title), stringResource(if (homeComesHere) R.string.onboarding_done_body else R.string.onboarding_done_body_apps))
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Text(stringResource(topBarWords(showGuide, showTvControls)), style = LoungeTheme.typography.meta, color = colors.dust)
        Text(stringResource(R.string.onboarding_done_back), style = LoungeTheme.typography.meta, color = colors.dust)
        Text(stringResource(R.string.onboarding_done_plugins), style = LoungeTheme.typography.meta, color = colors.dust)
    }
}

/**
 * The right-hand panel: a lamp in houselight with the step's glyph in it. The light reaches zero
 * inside the box.
 */
@Composable
private fun Lamp(icon: ImageVector) {
    val colors = LoungeTheme.colors
    Box(
        Modifier
            .size(560.dp)
            .drawBehind {
                drawSpill(SpillMask.soft, Offset(size.width / 2f, size.height / 2f), size.width / 2f, size.height / 2f, colors.houselight, 0.32f * colors.spillScale)
            },
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = null, tint = colors.limelight, modifier = Modifier.size(168.dp))
    }
}

/** The pairing code as the right-hand panel while the companion is on. */
@Composable
private fun PhoneArt(core: CoreClient, uiPrefs: Prefs.UiPrefs) {
    val colors = LoungeTheme.colors
    var pairing by remember { mutableStateOf<PairingInfo?>(null) }
    var url by remember { mutableStateOf<String?>(null) }
    var failed by remember { mutableStateOf<String?>(null) }
    val resources by rememberUpdatedState(LocalResources.current)
    // Starting binds a port and a new code writes its picture, so the server's calls run off the main thread.
    LaunchedEffect(uiPrefs.companionEnabled) {
        failed = null
        if (!uiPrefs.companionEnabled) { pairing = null; return@LaunchedEffect }
        withContext(Dispatchers.IO) { if (core.companionStatus().running) null else core.startCompanion(CoreClient.COMPANION_PORT) }
            ?.onFailure {
                failed = companionStartProblem(resources, it)
                return@LaunchedEffect
            }
        while (true) {
            val s = withContext(Dispatchers.IO) { core.companionStatus() }
            url = s.url
            // The core replaces a used code at once, so a new one is asked for only when it offers none.
            val live = s.livePairing()
            if (live != null) {
                pairing = live
                failed = null
            } else {
                withContext(Dispatchers.IO) { core.companionPairing() }.onSuccess { pairing = it; failed = null }.onFailure { pairing = null; failed = pairingProblem(resources, it) }
            }
            delay(2_000)
        }
    }
    val p = pairing
    val why = failed
    if (why != null) {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Lamp(LoungeIcons.Phone)
            Text(why, style = LoungeTheme.typography.body, color = colors.dust, textAlign = TextAlign.Center, modifier = Modifier.widthIn(max = 560.dp))
        }
    } else if (!uiPrefs.companionEnabled || p == null) {
        Lamp(LoungeIcons.Phone)
    } else {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Box(Modifier.size(320.dp).clip(RoundedCornerShape(20.dp)).background(colors.limelight)) {
                AsyncImage(model = p.qrPngPath, contentDescription = stringResource(R.string.onboarding_phone_qr), modifier = Modifier.fillMaxSize())
            }
            Spacer(Modifier.height(24.dp))
            Text(stringResource(R.string.onboarding_phone_type_code), style = LoungeTheme.typography.meta, color = colors.dust)
            Spacer(Modifier.height(6.dp))
            Text(p.code.chunked(3).joinToString(" "), style = LoungeTheme.typography.displayL, color = colors.limelight)
            Spacer(Modifier.height(8.dp))
            Text(url?.let { stringResource(R.string.onboarding_phone_at, it) } ?: "", style = LoungeTheme.typography.caption, color = colors.dust)
        }
    }
}

internal fun hasUsageAccess(context: Context): Boolean {
    val appOps = context.getSystemService(AppOpsManager::class.java) ?: return false
    // unsafeCheckOpNoThrow arrived in Android 10; Android 9 has only the older name.
    val mode = runCatching {
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.Q) {
            appOps.unsafeCheckOpNoThrow(AppOpsManager.OPSTR_GET_USAGE_STATS, Process.myUid(), context.packageName)
        } else {
            @Suppress("DEPRECATION")
            appOps.checkOpNoThrow(AppOpsManager.OPSTR_GET_USAGE_STATS, Process.myUid(), context.packageName)
        }
    }.getOrDefault(AppOpsManager.MODE_ERRORED)
    return mode == AppOpsManager.MODE_ALLOWED
}
