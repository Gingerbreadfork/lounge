package tv.lounge.feature.home.settings

import android.content.Intent
import android.net.Uri
import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.Stable
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.input.key.key
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import tv.lounge.core.CoreClient
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.R as DesignR
import tv.lounge.feature.home.R
import tv.lounge.feature.home.hasNotificationAccess
import tv.lounge.feature.home.hasTvListings
import tv.lounge.feature.home.hasUsageAccess
import tv.lounge.feature.home.sheets.SheetRow
import tv.lounge.feature.home.sheets.WHOLE
import tv.lounge.feature.home.title
import tv.lounge.power.asksForHomeNetwork
import tv.lounge.power.homeNetworkOpen

/**
 * One of Lounge's optional accesses, as Settings and the setup steps name it: its name, what it is
 * for, how to allow it on Lounge's page in Android's settings, and what is said when no screen can.
 */
internal enum class Access(val key: String, @StringRes val title: Int, @StringRes val what: Int, @StringRes val allow: Int, @StringRes val noScreen: Int) {
    TvListings("tv_listings", R.string.sheets_access_tv_listings, R.string.sheets_access_tv_listings_what, R.string.sheets_access_tv_listings_allow, R.string.sheets_access_tv_listings_no_screen),
    NowPlaying("notifications", R.string.sheets_access_notifications, R.string.sheets_access_notifications_what, R.string.sheets_access_notifications_allow, R.string.sheets_access_notifications_no_screen),
    Usage("usage", R.string.sheets_access_usage, R.string.sheets_access_usage_what, R.string.sheets_access_usage_allow, R.string.sheets_access_usage_no_screen),
    HomeNetwork("home_network", R.string.sheets_access_home_network, R.string.sheets_access_home_network_what, R.string.sheets_access_home_network_allow, R.string.sheets_access_home_network_no_screen);

    companion object {
        /** The accesses this TV's Android has a say in. */
        val asked: List<Access> get() = entries.filter { it != HomeNetwork || asksForHomeNetwork }
    }
}

private fun Access.granted(context: android.content.Context): Boolean = when (this) {
    Access.TvListings -> hasTvListings(context)
    Access.NowPlaying -> hasNotificationAccess(context)
    Access.Usage -> hasUsageAccess(context)
    Access.HomeNetwork -> homeNetworkOpen(context)
}

/** The system screen that allows an access; TV listings and the home network have a dialog instead. */
private fun Access.screen(): String? = when (this) {
    Access.TvListings, Access.HomeNetwork -> null
    Access.NowPlaying -> android.provider.Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS
    Access.Usage -> android.provider.Settings.ACTION_USAGE_ACCESS_SETTINGS
}

/**
 * Lounge's accesses and how to ask for each without leaving the sheet. Once Android stops showing
 * a dialog, the next press opens Lounge's page in Android's settings; an access with
 * no screen on this TV goes to Power Setup. Every way out says where it goes first.
 */
@Stable
internal class AccessAsker(private val context: android.content.Context, private val scope: kotlinx.coroutines.CoroutineScope) {
    var granted by mutableStateOf(read())
        private set
    private val refused = androidx.compose.runtime.mutableStateMapOf<Access, Boolean>()
    internal var pausedAt = 0L
    private var leaving = false
    internal var requestDialog: (String) -> Unit = {}
    internal var say: (String) -> Unit = {}
    internal var onPowerSetup: () -> Unit = {}

    private fun read() = Access.entries.associateWith { it.granted(context) }

    fun reread() {
        granted = read()
    }

    fun isOn(a: Access) = granted[a] == true

    private fun opens(intent: Intent) = runCatching { intent.resolveActivity(context.packageManager) != null }.getOrDefault(false)

    /** What the row says under its title: what the access is for, or where OK goes instead. */
    @StringRes
    fun note(a: Access): Int {
        val screen = a.screen()
        return when {
            isOn(a) -> a.what
            refused[a] == true -> R.string.sheets_access_wont_ask
            screen != null && !opens(Intent(screen)) -> R.string.sheets_access_no_screen
            else -> a.what
        }
    }

    fun ask(a: Access) {
        if (isOn(a) || leaving) return
        val screen = a.screen()
        when {
            screen != null -> leaveFor(Intent(screen), R.string.sheets_access_hint_find, a)
            refused[a] == true -> leaveFor(
                Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null)),
                a.allow,
                a,
            )
            else -> {
                val asked = android.os.SystemClock.uptimeMillis()
                requestDialog(a.key)
                scope.launch {
                    kotlinx.coroutines.delay(2_000)
                    reread()
                    // No dialog came up over Lounge, so Android has stopped asking.
                    if (!isOn(a) && pausedAt < asked) refused[a] = true
                }
            }
        }
    }

    /** Says [hint] and leaves it on screen a moment, then opens [intent]; Power Setup when nothing can. */
    private fun leaveFor(intent: Intent, @StringRes hint: Int, a: Access) {
        intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (!opens(intent)) {
            say(context.getString(a.noScreen))
            onPowerSetup()
            return
        }
        leaving = true
        say(context.getString(hint))
        scope.launch {
            kotlinx.coroutines.delay(1_500)
            leaving = false
            runCatching { context.startActivity(intent) }.onFailure {
                say(context.getString(a.noScreen))
                onPowerSetup()
            }
        }
    }
}

/** An [AccessAsker] that reads the accesses again whenever Lounge comes back to the front. */
@Composable
internal fun rememberAccessAsker(requestDialog: (String) -> Unit, say: (String) -> Unit, onPowerSetup: () -> Unit): AccessAsker {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val asker = remember { AccessAsker(context, scope) }
    asker.requestDialog = requestDialog
    asker.say = say
    asker.onPowerSetup = onPowerSetup
    LifecycleEventEffect(Lifecycle.Event.ON_PAUSE) { asker.pausedAt = android.os.SystemClock.uptimeMillis() }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { asker.reread() }
    return asker
}

/** An access as a row: its state as the value, what it is for underneath, and OK asks for it. */
@Composable
internal fun AccessRow(access: Access, asker: AccessAsker, focusRequester: FocusRequester? = null) {
    val colors = LoungeTheme.colors
    val on = asker.isOn(access)
    SheetRow(
        icon = when (access) {
            Access.TvListings -> LoungeIcons.Tv
            Access.NowPlaying -> LoungeIcons.Equaliser
            Access.Usage -> SettingsGlyphs.Clock
            Access.HomeNetwork -> LoungeIcons.Network
        },
        title = stringResource(access.title),
        subtitle = stringResource(asker.note(access)),
        subtitleLines = WHOLE,
        value = stringResource(if (on) DesignR.string.common_on else R.string.sheets_not_allowed),
        accent = if (on) colors.signal else colors.dust,
        onClick = { asker.ask(access) },
        focusRequester = focusRequester,
    )
}

/** Whether Android's dialog for the home network has come up by itself since Lounge started. */
internal var homeNetworkOffered = false

/**
 * The home network's row, on a sheet for something that [needs] it and on a TV that keeps it
 * from Lounge. Android's dialog comes up by itself the first time, so nobody has to work out why
 * nothing answers.
 */
@Composable
internal fun HomeNetworkRow(needs: Boolean, core: CoreClient, say: (String) -> Unit, onPowerSetup: () -> Unit) {
    val scope = rememberCoroutineScope()
    val access = rememberAccessAsker(
        requestDialog = { name -> scope.launch { withContext(Dispatchers.IO) { core.perform("permission:$name") } } },
        say = say,
        onPowerSetup = onPowerSetup,
    )
    val shut = needs && !access.isOn(Access.HomeNetwork)
    LaunchedEffect(shut) {
        if (shut && !homeNetworkOffered) {
            homeNetworkOffered = true
            access.ask(Access.HomeNetwork)
        }
    }
    // Once allowed the row stays and says On, so focus is not lost with it.
    var shown by remember { mutableStateOf(false) }
    if (shut) shown = true
    if (needs && shown) AccessRow(Access.HomeNetwork, access)
}
