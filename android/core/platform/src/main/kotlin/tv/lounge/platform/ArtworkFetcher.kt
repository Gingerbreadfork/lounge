package tv.lounge.platform

import android.content.ContentResolver
import android.content.Context
import android.net.Uri
import android.util.Log
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import java.io.File
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

/**
 * Copies artwork from http(s), content and android.resource URIs into a cache directory so the
 * artwork pipeline reads plain files. A URI is fetched once and refreshed after [maxAgeMs];
 * failures are remembered for an hour. The URIs come from other apps' rows and media sessions and
 * are read as Lounge, so file URIs and the providers [isOwnAuthority] names as Lounge's are refused.
 */
class ArtworkFetcher(
    private val resolver: ContentResolver,
    private val dir: File,
    private val maxAgeMs: Long = 7L * 86_400_000L,
    /** Lounge's version, which a server is told with each request. Empty where it is not known. */
    private val version: String = "",
    private val isOwnAuthority: (String) -> Boolean,
) {
    /** A fetcher reading as [context]'s app, which refuses the providers that app publishes. */
    constructor(context: Context, dir: File, maxAgeMs: Long = 7L * 86_400_000L) : this(
        context.contentResolver,
        dir,
        maxAgeMs,
        runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }.getOrNull().orEmpty(),
        { authority -> runCatching { context.packageManager.resolveContentProvider(authority, 0)?.packageName == context.packageName }.getOrDefault(true) },
    )

    private val userAgent = if (version.isEmpty()) "Lounge (Android TV)" else "Lounge/$version (Android TV)"

    private val failures = HashMap<String, Long>()

    /** Disk only: stale artwork is useful while a refresh is in flight or the TV is offline. */
    fun cached(uri: String, allowStale: Boolean = true): String? = usable(File(dir, "${sha1(sizedForTiles(uri))}.img"), allowStale)

    private fun usable(file: File, allowStale: Boolean): String? = file.takeIf {
        it.isFile && it.length() > 0 && (allowStale || System.currentTimeMillis() - it.lastModified() < maxAgeMs) &&
            urlInside(it) == null
    }?.absolutePath

    suspend fun fetch(uri: String): String? = withContext(Dispatchers.IO) {
        currentCoroutineContext().ensureActive()
        val uri = sizedForTiles(uri)
        val file = File(dir, "${sha1(uri)}.img")
        usable(file, allowStale = false)?.let { return@withContext it }
        val failedAt = synchronized(failures) { failures[uri] }
        if (failedAt != null && System.currentTimeMillis() - failedAt < RETRY_AFTER_MS) return@withContext usable(file, allowStale = true)
        var made: File? = null
        val started = System.currentTimeMillis()
        try {
            // A full disk refuses the file, which is one more way to end with no picture.
            dir.mkdirs()
            val tmp = File.createTempFile(file.name + ".", ".tmp", dir).also { made = it }
            open(Uri.parse(uri)).use { input -> copyBounded(input, tmp, started) }
            if (tmp.length() == 0L) throw IllegalStateException("empty")
            // Some providers answer a logo request with the logo's URL as text; follow it once.
            urlInside(tmp)?.let { target ->
                open(Uri.parse(target)).use { input -> copyBounded(input, tmp, started) }
                if (tmp.length() == 0L || urlInside(tmp) != null) throw IllegalStateException("empty redirect")
            }
            currentCoroutineContext().ensureActive()
            if (!tmp.renameTo(file)) {
                tmp.copyTo(file, overwrite = true)
                tmp.delete()
            }
            file.absolutePath
        } catch (e: CancellationException) {
            made?.delete()
            throw e
        } catch (e: Exception) {
            made?.delete()
            val now = System.currentTimeMillis()
            synchronized(failures) {
                failures.values.removeAll { now - it >= RETRY_AFTER_MS }
                failures[uri] = now
            }
            Log.d(TAG, "artwork ${forTheLog(uri)}: ${e.javaClass.simpleName} ${e.message?.takeUnless { "://" in it }.orEmpty()}")
            usable(file, allowStale = true)
        }
    }

    /** Where a picture comes from, for the log: an address may carry a key in its path or query. */
    internal fun forTheLog(uri: String): String = uri.substringBefore('?').substringBefore('#').let { plain ->
        val server = plain.substringAfter("://", "").substringBefore('/').substringAfterLast('@')
        if (server.isEmpty()) plain.substringBefore(':') else plain.substringBefore("://") + "://" + server
    }

    /**
     * Copies at most [MAX_BYTES], and only until [DEADLINE_MS] after [started]: no picture needs
     * more, and a server that trickles must not hold up the rest of the listings.
     */
    private suspend fun copyBounded(input: InputStream, file: File, started: Long) {
        file.outputStream().use { out ->
            val buf = ByteArray(64 * 1024)
            var total = 0L
            while (true) {
                currentCoroutineContext().ensureActive()
                val n = input.read(buf)
                if (n < 0) break
                total += n
                if (total > MAX_BYTES) throw IllegalStateException("larger than any picture")
                if (System.currentTimeMillis() - started > DEADLINE_MS) throw IllegalStateException("too slow")
                out.write(buf, 0, n)
            }
        }
    }

    /** The URL a tiny text "image" points at, or null when the file holds real image bytes. */
    private fun urlInside(file: File): String? {
        if (file.length() == 0L || file.length() > 2048) return null
        val text = runCatching { file.readBytes().toString(Charsets.UTF_8).trim() }.getOrNull() ?: return null
        return text.takeIf { (it.startsWith("http://") || it.startsWith("https://")) && !it.contains('\n') }
    }

    private fun open(uri: Uri): InputStream = when (uri.scheme?.lowercase()) {
        "content" -> {
            // A user id before the authority still reaches the provider it names.
            val authority = uri.authority?.substringAfterLast('@').orEmpty()
            if (authority.isEmpty() || isOwnAuthority(authority)) throw IllegalArgumentException("not another app's provider")
            resolver.openInputStream(uri) ?: throw IllegalStateException("no stream")
        }
        "android.resource" -> resolver.openInputStream(uri) ?: throw IllegalStateException("no stream")
        "http", "https" -> {
            val conn = URL(uri.toString()).openConnection() as HttpURLConnection
            try {
                conn.connectTimeout = 8_000
                conn.readTimeout = 8_000
                conn.instanceFollowRedirects = true
                conn.setRequestProperty("User-Agent", userAgent)
                if (conn.responseCode !in 200..299) throw IllegalStateException("HTTP ${conn.responseCode}")
                val type = conn.contentType.orEmpty().lowercase()
                if (type.startsWith("video/") || type.startsWith("audio/")) throw IllegalStateException("not a picture: $type")
                conn.inputStream
            } catch (e: Exception) {
                conn.disconnect()
                throw e
            }
        }
        else -> throw IllegalArgumentException("unsupported scheme")
    }

    /**
     * Delete cached files older than [maxAgeMs] that are not in [keep], and downloads abandoned an
     * hour ago. Of the rest that are not in [keep], the oldest go until no more than [mostBytes]
     * are left, but for those just fetched, which a row may be about to name.
     */
    fun prune(keep: Collection<String>, mostBytes: Long = MOST_KEPT_BYTES) {
        val keepNames = keep.map { File(it).name }.toHashSet()
        val now = System.currentTimeMillis()
        val left = ArrayList<File>()
        dir.listFiles()?.forEach { f ->
            val stale = if (f.name.endsWith(".tmp")) f.lastModified() < now - 3_600_000L else f.lastModified() < now - maxAgeMs
            if (f.name !in keepNames && stale) f.delete() else left += f
        }
        var bytes = left.sumOf { it.length() }
        for (f in left.filter { it.name !in keepNames && !it.name.endsWith(".tmp") && it.lastModified() < now - JUST_FETCHED_MS }.sortedBy { it.lastModified() }) {
            if (bytes <= mostBytes) break
            val freed = f.length()
            if (f.delete()) bytes -= freed
        }
    }

    private fun sha1(s: String): String {
        val digest = MessageDigest.getInstance("SHA-1").digest(s.toByteArray())
        val hex = CharArray(digest.size * 2)
        digest.forEachIndexed { i, b ->
            hex[i * 2] = HEX[(b.toInt() shr 4) and 0xF]
            hex[i * 2 + 1] = HEX[b.toInt() and 0xF]
        }
        return String(hex)
    }

    private companion object {
        const val TAG = "LoungeArt"
        /** Android clears an app's cache when it grows too large, the home's own pictures included, so this folder keeps within bounds. */
        const val MOST_KEPT_BYTES = 150L * 1024 * 1024
        const val JUST_FETCHED_MS = 5 * 60_000L
        const val HEX = "0123456789abcdef"
        /** The most the artwork pipeline will decode. */
        const val MAX_BYTES = 12L * 1024 * 1024
        const val DEADLINE_MS = 30_000L
        /** How long a URI that failed is left alone. */
        const val RETRY_AFTER_MS = 3_600_000L
    }
}
