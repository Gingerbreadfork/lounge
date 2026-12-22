package tv.lounge.feature.home

import android.content.ComponentName
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ActivityInfo
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf

/** Gives this TV a screen named [name] in [owner] that answers [action]. */
internal fun tvHasScreen(action: String, name: String, owner: String = "com.android.tv.settings", category: String? = null) {
    val packages = shadowOf(RuntimeEnvironment.getApplication().packageManager)
    packages.addOrUpdateActivity(ActivityInfo().apply { packageName = owner; this.name = name; exported = true })
    packages.addIntentFilterForActivity(
        ComponentName(owner, name),
        IntentFilter(action).apply {
            addCategory(Intent.CATEGORY_DEFAULT)
            category?.let { addCategory(it) }
        },
    )
}
