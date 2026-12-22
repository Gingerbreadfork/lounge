package tv.lounge.collector.apps

import android.app.AppOpsManager
import android.app.usage.UsageStatsManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.content.pm.ResolveInfo
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.drawable.Drawable
import android.os.Build
import android.os.Process
import android.util.Log
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import org.json.JSONObject
import tv.lounge.core.AppRecord
import tv.lounge.core.AppUsage
import java.io.File
import java.io.FileOutputStream

/**
 * Reads installed TV apps, renders their banners and icons to PNG files in the cache when a package
 * changes, and reports usage recency. Ordering and visibility are the core's job.
 */
class AppsCollector(private val context: Context) {
    private val pm: PackageManager = context.packageManager
    private val bannerDir = File(context.cacheDir, "banners").apply { mkdirs() }
    private val indexFile = File(bannerDir, "index.json")
    /** One collection at a time: they share the index and the picture files. */
    private val collecting = Mutex()
    /** The apps whose pictures did not all come out, for the version each had then. */
    private val failed = HashMap<String, Failed>()

    private class Failed(val lastUpdate: Long, val tries: Int)

    /** Every launchable TV app, with banner and icon files ready for the core. */
    suspend fun snapshot(includeMobileApps: Boolean = false): List<AppRecord> = withContext(Dispatchers.IO) {
        collecting.withLock { collect(includeMobileApps) }
    }

    /** This build of Lounge, or another one installed beside it: a home screen is not an app on itself. */
    private fun isLounge(ri: ResolveInfo): Boolean =
        ri.activityInfo.packageName == context.packageName || ri.activityInfo.name == LOUNGE_ACTIVITY

    private fun collect(includeMobileApps: Boolean): List<AppRecord> {
        val index = loadIndex()
        val leanback = pm.queryIntentActivities(
            Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LEANBACK_LAUNCHER),
            PackageManager.MATCH_ALL,
        )
        val seen = HashSet<String>()
        val records = ArrayList<AppRecord>(leanback.size)
        for (ri in leanback) {
            val pkg = ri.activityInfo.packageName
            if (isLounge(ri) || !seen.add(pkg)) continue
            records += record(ri, index, isLeanback = true)
        }
        if (includeMobileApps) {
            val mobile = pm.queryIntentActivities(
                Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER),
                PackageManager.MATCH_ALL,
            )
            for (ri in mobile) {
                val pkg = ri.activityInfo.packageName
                if (isLounge(ri) || !seen.add(pkg)) continue
                records += record(ri, index, isLeanback = false)
            }
        }
        saveIndex(index)
        pruneOrphans(records)
        return records
    }

    /** Last-used time per package from UsageStats, or empty when the permission isn't granted. */
    fun usage(daysBack: Int = 30): List<AppUsage> {
        if (!hasUsageAccess()) return emptyList()
        val usm = context.getSystemService(Context.USAGE_STATS_SERVICE) as UsageStatsManager
        val end = System.currentTimeMillis()
        val start = end - daysBack * 86_400_000L
        val stats = usm.queryAndAggregateUsageStats(start, end)
        return stats.values
            .filter { it.lastTimeUsed > 0 }
            .map { AppUsage(it.packageName, it.lastTimeUsed) }
    }

    fun hasUsageAccess(): Boolean {
        val appOps = context.getSystemService(Context.APP_OPS_SERVICE) as AppOpsManager
        val mode = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            appOps.unsafeCheckOpNoThrow(AppOpsManager.OPSTR_GET_USAGE_STATS, Process.myUid(), context.packageName)
        } else {
            @Suppress("DEPRECATION")
            appOps.checkOpNoThrow(AppOpsManager.OPSTR_GET_USAGE_STATS, Process.myUid(), context.packageName)
        }
        return mode == AppOpsManager.MODE_ALLOWED
    }

    /** Emits whenever a package is added, removed or replaced. */
    fun packageChanges(): Flow<String> = callbackFlow {
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(c: Context, intent: Intent) {
                val pkg = intent.data?.schemeSpecificPart ?: return
                trySend(pkg)
            }
        }
        val filter = IntentFilter().apply {
            addAction(Intent.ACTION_PACKAGE_ADDED)
            addAction(Intent.ACTION_PACKAGE_REMOVED)
            addAction(Intent.ACTION_PACKAGE_REPLACED)
            addAction(Intent.ACTION_PACKAGE_CHANGED)
            addDataScheme("package")
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            context.registerReceiver(receiver, filter, Context.RECEIVER_EXPORTED)
        } else {
            @Suppress("UnspecifiedRegisterReceiverFlag")
            context.registerReceiver(receiver, filter)
        }
        awaitClose { context.unregisterReceiver(receiver) }
    }

    private fun record(ri: ResolveInfo, index: JSONObject, isLeanback: Boolean): AppRecord {
        val ai = ri.activityInfo
        val pkg = ai.packageName
        val appInfo = ai.applicationInfo
        val pkgInfo = runCatching { pm.getPackageInfo(pkg, 0) }.getOrNull()
        val lastUpdate = pkgInfo?.lastUpdateTime ?: 0L
        val firstInstall = pkgInfo?.firstInstallTime ?: 0L
        val label = ri.loadLabel(pm)?.toString()?.ifBlank { pkg } ?: pkg

        val bannerFile = File(bannerDir, "$pkg.banner.png")
        val iconFile = File(bannerDir, "$pkg.icon.png")
        val stamp = index.optLong(pkg, -1L)
        val tries = failed[pkg]?.takeIf { it.lastUpdate == lastUpdate }?.tries ?: 0
        if ((stamp != lastUpdate || !iconFile.exists()) && tries < MAX_TRIES) {
            val bannerDone = render(640, 360, bannerFile) { ri.activityInfo.loadBanner(pm) ?: appInfo.loadBanner(pm) }
            val iconDone = render(256, 256, iconFile) { ri.loadIcon(pm) ?: appInfo.loadIcon(pm) }
            if (bannerDone && iconDone) {
                index.put(pkg, lastUpdate)
                failed.remove(pkg)
            } else {
                failed[pkg] = Failed(lastUpdate, tries + 1)
            }
        }

        val isGame = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            appInfo.category == ApplicationInfo.CATEGORY_GAME || (appInfo.flags and ApplicationInfo.FLAG_IS_GAME) != 0
        } else {
            @Suppress("DEPRECATION")
            (appInfo.flags and ApplicationInfo.FLAG_IS_GAME) != 0
        }

        return AppRecord(
            `package` = pkg,
            activity = ai.name,
            label = label,
            bannerPath = bannerFile.takeIf { it.exists() }?.absolutePath,
            iconPath = iconFile.takeIf { it.exists() }?.absolutePath,
            lastUsedMs = null,
            installedMs = firstInstall,
            isGame = isGame,
            isLeanback = isLeanback,
        )
    }

    /**
     * Draws what [load] gives into [out] as a PNG, or removes [out] where it gives nothing. False
     * when it could not, as when another app's picture is too large for the memory there is.
     */
    private fun render(width: Int, height: Int, out: File, load: () -> Drawable?): Boolean {
        return try {
            val drawable = load()
            if (drawable == null) {
                out.delete()
                return true
            }
            val bmp = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
            val canvas = Canvas(bmp)
            drawable.setBounds(0, 0, width, height)
            drawable.draw(canvas)
            val tmp = File.createTempFile(out.name + ".", ".tmp", bannerDir)
            FileOutputStream(tmp).use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
            if (!tmp.renameTo(out)) {
                tmp.copyTo(out, overwrite = true)
                tmp.delete()
            }
            bmp.recycle()
            true
        } catch (e: Throwable) {
            Log.w(TAG, "render ${out.name} failed", e)
            out.delete()
            false
        }
    }

    private fun loadIndex(): JSONObject =
        runCatching { JSONObject(indexFile.readText()) }.getOrDefault(JSONObject())

    private fun saveIndex(index: JSONObject) {
        runCatching { indexFile.writeText(index.toString()) }.onFailure { Log.w(TAG, "save index", it) }
    }

    /** Deletes pictures of apps that are gone, and temporary files a failed render left behind. */
    private fun pruneOrphans(records: List<AppRecord>) {
        val keep = records.flatMap { listOfNotNull(it.bannerPath, it.iconPath) }.map { File(it).name }.toHashSet()
        bannerDir.listFiles()?.forEach { f ->
            if (f.name != indexFile.name && f.name !in keep) f.delete()
        }
    }

    private companion object {
        const val TAG = "LoungeApps"
        /** How often one version of an app may fail before its pictures are left alone until Lounge next starts. */
        const val MAX_TRIES = 3
        /** The home activity every build of Lounge shares, whatever its application id. */
        const val LOUNGE_ACTIVITY = "tv.lounge.launcher.MainActivity"
    }
}
