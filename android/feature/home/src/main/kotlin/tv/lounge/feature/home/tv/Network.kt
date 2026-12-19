package tv.lounge.feature.home.tv

import android.content.Context
import android.content.Intent
import android.content.res.Resources
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.feature.home.R
import tv.lounge.feature.home.sheets.SheetRow

/** How long the TV must be without a network before the top bar says so. Wi-Fi takes a moment to come back after boot or sleep. */
internal const val OFFLINE_GRACE_MS = 10_000L

/** How the TV reaches the internet. */
internal enum class Link { None, Wifi, Ethernet, Other }

/**
 * The link a network gives. Android's own test of the internet is not asked for, since a home
 * network may block it.
 */
internal fun linkOf(capabilities: NetworkCapabilities?): Link = when {
    capabilities == null || !capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) -> Link.None
    capabilities.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) -> Link.Ethernet
    capabilities.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> Link.Wifi
    else -> Link.Other
}

/**
 * Whether a network's traffic goes through a VPN. Any VPN app counts and none is named, and one
 * set to leave Lounge out is not seen.
 */
internal fun throughVpn(capabilities: NetworkCapabilities?): Boolean =
    capabilities != null && capabilities.hasTransport(NetworkCapabilities.TRANSPORT_VPN)

/** How the TV reaches the internet, and whether through a VPN. */
internal data class Connection(val link: Link, val vpn: Boolean)

private fun connectionOf(capabilities: NetworkCapabilities?) = Connection(linkOf(capabilities), throughVpn(capabilities))

/** The connection in use now. A TV that cannot be asked is taken to have one. */
private fun Context.connection(): Connection = runCatching {
    val manager = getSystemService(ConnectivityManager::class.java) ?: return@runCatching Connection(Link.Other, false)
    connectionOf(manager.getNetworkCapabilities(manager.activeNetwork))
}.getOrDefault(Connection(Link.Other, false))

/** [connection] now, and again each time it changes. */
private fun Context.connections(): Flow<Connection> = callbackFlow {
    val manager = getSystemService(ConnectivityManager::class.java)
    val callback = object : ConnectivityManager.NetworkCallback() {
        private var current: Network? = null

        override fun onCapabilitiesChanged(network: Network, capabilities: NetworkCapabilities) {
            current = network
            trySend(connectionOf(capabilities))
        }

        // Only the network in use counts: one left behind for another may be reported lost later.
        override fun onLost(network: Network) {
            if (network != current) return
            current = null
            trySend(Connection(Link.None, false))
        }
    }
    // The callback says nothing while there is no network, so the first answer is read here.
    trySend(connection())
    val registered = manager != null && runCatching { manager.registerDefaultNetworkCallback(callback) }.isSuccess
    awaitClose { if (registered) runCatching { manager?.unregisterNetworkCallback(callback) } }
}.distinctUntilChanged()

/** The TV's link, each time it changes. */
private fun Context.links(): Flow<Link> = connections().map { it.link }.distinctUntilChanged()

/** The TV's connection now, followed while Lounge is on screen. */
@Composable
internal fun rememberConnection(): State<Connection> {
    val context = LocalContext.current.applicationContext
    return remember(context) { context.connections() }.collectAsStateWithLifecycle(initialValue = remember(context) { context.connection() })
}

/** What the Network row says of a connection: how the TV is linked, and that it goes through a VPN when it does. */
internal fun connectionWords(resources: Resources, connection: Connection): String {
    val link = resources.getString(
        when (connection.link) {
            Link.Wifi -> R.string.sheets_network_wifi
            Link.Ethernet -> R.string.sheets_network_ethernet
            Link.Other -> R.string.sheets_network_connected
            Link.None -> R.string.top_bar_no_connection
        },
    )
    return if (connection.vpn && connection.link != Link.None) resources.getString(R.string.sheets_network_vpn, link) else link
}

/** The row in Settings, This TV that says how the TV is connected and opens the TV's network [screen]. */
@Composable
internal fun NetworkSettingsRow(screen: Intent) {
    val context = LocalContext.current
    val colors = LoungeTheme.colors
    val connection by rememberConnection()
    SheetRow(
        icon = if (connection.link == Link.Ethernet) LoungeIcons.Ethernet else LoungeIcons.Network,
        title = stringResource(R.string.sheets_network_title),
        subtitle = stringResource(R.string.sheets_network_subtitle),
        value = connectionWords(LocalResources.current, connection),
        accent = if (connection.link == Link.None) colors.ember else colors.signal,
        onClick = { runCatching { context.startActivity(screen) } },
    )
}

/**
 * True once the TV has been without a network for [OFFLINE_GRACE_MS] with Lounge on screen, and
 * false as soon as one is back.
 */
@Composable
internal fun rememberOffline(): State<Boolean> {
    val context = LocalContext.current.applicationContext
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    return produceState(false, context, lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            context.links().map { it != Link.None }.distinctUntilChanged().collectLatest { online ->
                if (online) {
                    value = false
                } else if (!value) {
                    delay(OFFLINE_GRACE_MS)
                    value = true
                }
            }
        }
    }
}
