package tv.lounge.power

import android.content.Context
import android.content.pm.PackageManager
import android.os.Build

/** What Android 17 wants an app to hold before it may reach, or be reached from, the home network. */
const val ACCESS_LOCAL_NETWORK = "android.permission.ACCESS_LOCAL_NETWORK"

/** Whether this Android keeps the home network from apps that have not been allowed it. */
val asksForHomeNetwork: Boolean get() = Build.VERSION.SDK_INT >= 37

/** Whether Lounge may reach the home network, which any Android before 17 allows. */
fun homeNetworkOpen(context: Context): Boolean =
    !asksForHomeNetwork || context.checkSelfPermission(ACCESS_LOCAL_NETWORK) == PackageManager.PERMISSION_GRANTED
