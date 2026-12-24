package tv.lounge.launcher

import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Says when the TV has a network to use again: as soon as Android has found the internet through
 * it, or a few seconds after it came for one that leads nowhere but the home.
 */
internal class NetworkBack(private val scope: CoroutineScope, private val tell: () -> Unit) : ConnectivityManager.NetworkCallback() {
    private var telling: Job? = null
    private var current: Network? = null
    private var reached: Network? = null

    override fun onAvailable(network: Network) {
        current = network
        tellIn(UNPROVEN_MS)
    }

    override fun onCapabilitiesChanged(network: Network, capabilities: NetworkCapabilities) {
        // The internet can go and come back on a network that stays, as when only the router's own line drops.
        if (!capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)) {
            if (network == reached) reached = null
            return
        }
        if (network == reached) return
        reached = network
        tellIn(PROVEN_MS)
    }

    override fun onLost(network: Network) {
        if (network == reached) reached = null
        // A network that another has already taken over from takes nothing with it.
        if (network != current) return
        current = null
        telling?.cancel()
    }

    private fun tellIn(ms: Long) {
        telling?.cancel()
        telling = scope.launch(Dispatchers.IO) {
            delay(ms)
            tell()
        }
    }

    private companion object {
        /** How long a network is given to prove it reaches the internet before it is used as it is. */
        const val UNPROVEN_MS = 8_000L
        const val PROVEN_MS = 500L
    }
}
