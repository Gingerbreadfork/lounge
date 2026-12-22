package tv.lounge.collector.apps

import android.app.Application
import android.content.ComponentName
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ActivityInfo
import android.content.pm.ApplicationInfo
import android.content.pm.PackageInfo
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.Drawable
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements
import org.robolectric.shadows.ShadowApplicationPackageManager
import tv.lounge.core.AppRecord

/** What an app whose pictures cannot be loaded or drawn costs the rest of the list. */
@RunWith(RobolectricTestRunner::class)
@Config(shadows = [AppPicturesTest.Pictures::class])
class AppPicturesTest {
    /** Hands out the pictures set in [pictures], each made when it is asked for. */
    @Implements(className = "android.app.ApplicationPackageManager")
    class Pictures : ShadowApplicationPackageManager() {
        @Implementation
        override fun getDrawable(packageName: String?, resId: Int, appInfo: ApplicationInfo?): Drawable? = pictures["$packageName/$resId"]?.invoke()
    }

    /** One that is loaded and then too large to draw. */
    private class TooLarge : ColorDrawable(Color.RED) {
        override fun draw(canvas: Canvas) {
            draws++
            throw OutOfMemoryError("too large")
        }
    }

    private val context: Application = RuntimeEnvironment.getApplication()

    init {
        pictures.clear()
        draws = 0
    }

    private fun install(pkg: String, updated: Long = 1, banner: () -> Drawable? = { ColorDrawable(Color.BLUE) }, icon: () -> Drawable? = { ColorDrawable(Color.GREEN) }) {
        val pm = shadowOf(context.packageManager)
        val app = ApplicationInfo().apply { packageName = pkg; name = pkg }
        val activity = ActivityInfo().apply {
            packageName = pkg
            name = "$pkg.Main"
            applicationInfo = app
            this.banner = BANNER
            this.icon = ICON
        }
        pm.installPackage(PackageInfo().apply { packageName = pkg; applicationInfo = app; lastUpdateTime = updated })
        pm.addOrUpdateActivity(activity)
        pm.addIntentFilterForActivity(ComponentName(pkg, activity.name), IntentFilter(Intent.ACTION_MAIN).apply { addCategory(Intent.CATEGORY_LEANBACK_LAUNCHER) })
        pictures["$pkg/$BANNER"] = banner
        pictures["$pkg/$ICON"] = icon
    }

    private fun AppsCollector.apps(): Map<String, AppRecord> = runBlocking { snapshot() }.associateBy { it.`package` }

    @Test
    fun aPictureTooLargeToDrawCostsItsAppOnlyThatPicture() {
        install("tv.bad", banner = { TooLarge() })
        install("tv.good")
        val apps = AppsCollector(context).apps()
        assertEquals(setOf("tv.bad", "tv.good"), apps.keys)
        assertNull(apps.getValue("tv.bad").bannerPath)
        assertNotNull(apps.getValue("tv.bad").iconPath)
        assertNotNull(apps.getValue("tv.good").bannerPath)
        assertNotNull(apps.getValue("tv.good").iconPath)
    }

    @Test
    fun aPictureThatCannotBeLoadedCostsItsAppOnlyThatPicture() {
        install("tv.bad", banner = { throw OutOfMemoryError("too large") }, icon = { throw IllegalStateException("broken") })
        install("tv.good")
        val apps = AppsCollector(context).apps()
        assertEquals(setOf("tv.bad", "tv.good"), apps.keys)
        assertNull(apps.getValue("tv.bad").bannerPath)
        assertNull(apps.getValue("tv.bad").iconPath)
        assertNotNull(apps.getValue("tv.good").iconPath)
    }

    @Test
    fun aPictureThatKeepsFailingIsLeftUntilItsAppIsUpdated() {
        install("tv.bad", banner = { TooLarge() })
        val collector = AppsCollector(context)
        repeat(6) { collector.apps() }
        assertEquals(3, draws)
        install("tv.bad", updated = 2)
        assertNotNull(collector.apps().getValue("tv.bad").bannerPath)
    }

    private companion object {
        const val BANNER = 1
        const val ICON = 2
        val pictures = HashMap<String, () -> Drawable?>()
        var draws = 0
    }
}
