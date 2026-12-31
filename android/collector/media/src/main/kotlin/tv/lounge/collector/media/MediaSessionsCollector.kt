package tv.lounge.collector.media

import android.content.ComponentName
import android.content.Context
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.media.MediaMetadata
import android.media.session.MediaController
import android.media.session.MediaSession
import android.media.session.MediaSessionManager
import android.media.session.PlaybackState
import android.os.Handler
import android.os.Looper
import android.util.Log
import androidx.core.app.NotificationManagerCompat
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.launch
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.flow.flowOn
import tv.lounge.core.PlaybackStatus
import tv.lounge.core.SessionRecord
import tv.lounge.platform.ArtworkFetcher
import java.io.File
import java.io.FileOutputStream
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicReference

/**
 * Observes active media sessions once notification access is granted: what is playing, where it is
 * up to, which transport commands work. Album art goes to a cache file for the artwork pipeline,
 * whether the session hands over a picture or only names one.
 */
class MediaSessionsCollector(private val context: Context) {
    private val manager = context.getSystemService(Context.MEDIA_SESSION_SERVICE) as MediaSessionManager
    private val component = ComponentName(context, NowPlayingListener::class.java)
    private val artDir = File(context.cacheDir, "sessions").apply { mkdirs() }
    private val artwork = ArtworkFetcher(context, File(context.cacheDir, "sessionart"), maxAgeMs = 86_400_000L)
    /** The file for each of the art URIs asked for most recently, and the URIs still being fetched. */
    private val fetchedArt = object : LinkedHashMap<String, String>(16, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, String>?) = size > KEPT_ART
    }
    private val fetchingArt = java.util.concurrent.ConcurrentHashMap.newKeySet<String>()
    private val pm: PackageManager = context.packageManager
    private val main = Handler(Looper.getMainLooper())

    @Volatile private var controllers: List<MediaController> = emptyList()
    /** When each package's session was first seen, for sessions that report no time of their own. */
    private val firstSeen = java.util.concurrent.ConcurrentHashMap<String, Long>()

    fun isEnabled(): Boolean =
        NotificationManagerCompat.getEnabledListenerPackages(context).contains(context.packageName)

    /**
     * Current sessions, re-emitted on every metadata or playback-state change, or empty without
     * access. Without [withArt] no picture is prepared and no queue is read, for a reader that
     * wants only what plays.
     * Sessions are attached and let go on the main thread, where their callbacks arrive.
     */
    fun sessions(withArt: Boolean = true): Flow<List<SessionRecord>> = callbackFlow {
        if (!isEnabled()) {
            trySend(emptyList())
            awaitClose { }
            return@callbackFlow
        }
        val callbacks = HashMap<MediaController, MediaController.Callback>()
        val following = AtomicReference<List<Followed>>(emptyList())
        val apps = ConcurrentHashMap<String, App>()
        var closed = false
        val requests = Channel<Unit>(Channel.CONFLATED)
        fun publish() {
            requests.trySend(Unit)
        }
        // One publication at a time, each of the latest sessions, so an older list never lands
        // after a newer one. Album art is encoded to disk here, off the main thread.
        launch(Dispatchers.IO) {
            for (r in requests) {
                val followed = following.get()
                trySend(followed.map { f -> record(f, followed, withArt, apps) { uri -> uriArt(uri, this@callbackFlow) { publish() } } })
            }
        }
        fun attach(list: List<MediaController>) {
            // A change of sessions queued before the close must not register anything.
            if (closed) return
            callbacks.forEach { (c, cb) -> c.unregisterCallback(cb) }
            callbacks.clear()
            controllers = list
            apps.keys.retainAll(list.mapTo(HashSet()) { it.packageName })
            following.set(list.map { c ->
                val f = Followed(c)
                // Callbacks carry what changed, so a change of state costs no fetch of the metadata.
                val cb = object : MediaController.Callback() {
                    override fun onMetadataChanged(metadata: MediaMetadata?) {
                        f.about.set(About.of(c.packageName, metadata, withArt))
                        publish()
                    }
                    override fun onPlaybackStateChanged(state: PlaybackState?) {
                        f.state.set(Heard(state))
                        publish()
                    }
                    override fun onQueueChanged(queue: MutableList<MediaSession.QueueItem>?) {
                        f.queue.set(SessionQueue.of(queue))
                        publish()
                    }
                    override fun onSessionDestroyed() {
                        f.state.set(Heard(null))
                        publish()
                    }
                }
                c.registerCallback(cb, main)
                callbacks[c] = cb
                f
            })
            publish()
        }
        val listener = MediaSessionManager.OnActiveSessionsChangedListener { list -> attach(list ?: emptyList()) }
        try {
            manager.addOnActiveSessionsChangedListener(listener, component, main)
            attach(manager.getActiveSessions(component))
        } catch (e: SecurityException) {
            Log.w(TAG, "notification access not granted", e)
            trySend(emptyList())
        }
        awaitClose {
            closed = true
            runCatching { manager.removeOnActiveSessionsChangedListener(listener) }
            callbacks.forEach { (c, cb) -> runCatching { c.unregisterCallback(cb) } }
        }
    }.flowOn(Dispatchers.Main.immediate)

    /**
     * Transport command for the session owned by [packageName]: play-pause, play, pause, next, previous, stop,
     * or seek= with a place in milliseconds. The sessions are asked for afresh, since [sessions] may not be
     * collected at the time.
     */
    fun send(packageName: String, command: String): Boolean {
        val current = runCatching { manager.getActiveSessions(component) }.getOrNull() ?: controllers
        val c = current.firstOrNull { it.packageName == packageName } ?: return false
        val t = c.transportControls
        when (command) {
            "play-pause" -> if (unpacked(packageName) { c.playbackState }?.state == PlaybackState.STATE_PLAYING) t.pause() else t.play()
            "play" -> t.play()
            "pause" -> t.pause()
            "next" -> t.skipToNext()
            "previous" -> t.skipToPrevious()
            "stop" -> t.stop()
            else -> {
                val place = command.removePrefix(SEEK).takeIf { it != command }?.toLongOrNull()?.takeIf { it >= 0 } ?: return false
                t.seekTo(place)
            }
        }
        return true
    }

    private fun record(
        f: Followed,
        followed: List<Followed>,
        withArt: Boolean,
        apps: MutableMap<String, App>,
        uriArt: (String) -> String?,
    ): SessionRecord {
        val c = f.controller
        // Read once from the session until its callbacks say more.
        val about = f.about.orRead { About.of(c.packageName, unpacked(c.packageName) { c.metadata }, withArt) }
        val ps = f.state.orRead { Heard(unpacked(c.packageName) { c.playbackState }) }.state
        val status = when (ps?.state) {
            PlaybackState.STATE_PLAYING, PlaybackState.STATE_BUFFERING, PlaybackState.STATE_FAST_FORWARDING,
            PlaybackState.STATE_REWINDING, PlaybackState.STATE_SKIPPING_TO_NEXT, PlaybackState.STATE_SKIPPING_TO_PREVIOUS,
            -> PlaybackStatus.PLAYING
            PlaybackState.STATE_PAUSED -> PlaybackStatus.PAUSED
            else -> PlaybackStatus.STOPPED
        }
        val actions = ps?.actions ?: 0L
        // A playing session's position is carried to now, within its length. Any other keeps the time
        // its state last changed, so a paused session does not look recently used.
        val now = System.currentTimeMillis()
        val stateTime = ps?.lastPositionUpdateTime?.takeIf { it > 0 }
        val playing = status == PlaybackStatus.PLAYING
        val position = ps?.let { s ->
            s.position.takeIf { it >= 0 }?.let { p ->
                if (playing && stateTime != null) {
                    val carried = p + ((android.os.SystemClock.elapsedRealtime() - stateTime) * s.playbackSpeed).toLong()
                    (about.durationMs?.let { carried.coerceAtMost(it) } ?: carried).coerceAtLeast(0)
                } else p
            }
        }
        val updated = when {
            playing -> now
            stateTime != null -> now - (android.os.SystemClock.elapsedRealtime() - stateTime)
            else -> firstSeen.getOrPut(c.packageName) { now }
        }
        val app = apps.getOrPut(c.packageName) { app(c.packageName) }
        // Only the screen names what plays next, so no other reader pays for a queue.
        val upNext = if (withArt) f.following.next(f.queue.orRead { SessionQueue.of(unpacked(c.packageName) { c.queue }) }, ps?.activeQueueItemId, about.title) else emptyList()
        return SessionRecord(
            `package` = c.packageName,
            appLabel = app.label,
            title = about.title,
            subtitle = about.subtitle,
            artPath = if (withArt) art(f, about, followed, uriArt) else null,
            durationMs = about.durationMs,
            positionMs = position,
            status = status,
            canPause = actions and (PlaybackState.ACTION_PAUSE or PlaybackState.ACTION_PLAY_PAUSE) != 0L,
            canPlay = actions and (PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PLAY_PAUSE) != 0L,
            canSkipNext = actions and PlaybackState.ACTION_SKIP_TO_NEXT != 0L,
            canSkipPrevious = actions and PlaybackState.ACTION_SKIP_TO_PREVIOUS != 0L,
            updatedMs = updated,
            album = about.album,
            audioApp = app.audio,
            canSeek = actions and PlaybackState.ACTION_SEEK_TO != 0L && about.durationMs != null,
            upNext = upNext,
        )
    }

    /**
     * The file of the picture [about] names, written from its bitmap the first time it is asked for.
     * Writing it removes the package's other files unless one of [followed] names them.
     */
    private fun art(f: Followed, about: About, followed: List<Followed>, uriArt: (String) -> String?): String? {
        val key = about.artKey ?: return about.artUri?.let(uriArt)
        val pkg = f.controller.packageName
        val file = File(artDir, artName(pkg, key))
        if (!file.exists()) {
            // A file cleared away after its bitmap was let go is written again from a fresh read.
            val bitmap = about.bitmap
                ?: About.of(pkg, unpacked(pkg) { f.controller.metadata }, withArt = true).takeIf { it.artKey == key }?.bitmap
            // Another collection of the sessions can be writing the same file.
            if (bitmap != null) synchronized(artDir) {
                if (!file.exists()) {
                    runCatching {
                        artDir.mkdirs()
                        val tmp = File(file.path + ".tmp")
                        FileOutputStream(tmp).use { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }
                        if (!tmp.renameTo(file)) { tmp.copyTo(file, overwrite = true); tmp.delete() }
                        val named = followed.mapNotNullTo(hashSetOf(file.name)) { o ->
                            o.about.get()?.artKey?.let { artName(o.controller.packageName, it) }
                        }
                        artDir.listFiles()?.filter { it.name.startsWith("$pkg-") && it.name !in named }?.forEach { it.delete() }
                    }.onFailure { Log.w(TAG, "art for $pkg", it) }
                }
            }
        }
        if (about.bitmap != null) f.about.compareAndSet(about, about.copy(bitmap = null))
        return file.takeIf { it.exists() }?.absolutePath
    }

    /**
     * The cached file for art named by [uri], or null until it has been fetched. The first ask starts
     * the fetch in [scope], and [onFetched] runs once the file is there.
     */
    private fun uriArt(uri: String, scope: CoroutineScope, onFetched: () -> Unit): String? {
        synchronized(fetchedArt) { fetchedArt[uri] }?.let { path -> if (File(path).exists()) return path }
        if (fetchingArt.add(uri)) {
            scope.launch(Dispatchers.IO) {
                try {
                    val path = artwork.fetch(uri) ?: return@launch
                    val kept = synchronized(fetchedArt) {
                        fetchedArt[uri] = path
                        fetchedArt.values.toList()
                    }
                    artwork.prune(kept)
                    onFetched()
                } finally {
                    fetchingArt.remove(uri)
                }
            }
        }
        return null
    }

    private fun artName(pkg: String, key: String) = "$pkg-$key.png"

    private fun app(pkg: String): App = runCatching {
        val info = pm.getApplicationInfo(pkg, 0)
        App(pm.getApplicationLabel(info).toString(), audio = info.category == ApplicationInfo.CATEGORY_AUDIO)
    }.getOrDefault(App(pkg, audio = false))

    /** What Android says of an app with a session. */
    private class App(val label: String, val audio: Boolean)

    /** One followed session. Each value is null until a callback gives it or it is first read. */
    private class Followed(val controller: MediaController) {
        val about = AtomicReference<About?>()
        val state = AtomicReference<Heard?>()
        val queue = AtomicReference<SessionQueue?>()
        /** Read only where records are made, one at a time. */
        val following = QueueFollowing()
    }

    /** A playback state as last heard, which may be none. */
    private class Heard(val state: PlaybackState?)

    /** What a session's metadata says. Its [bitmap] is held only until the picture is on disk. */
    private data class About(
        val title: String?,
        val subtitle: String?,
        val album: String?,
        val durationMs: Long?,
        /** Names the picture the metadata carries, or null when it carries none. */
        val artKey: String?,
        val artUri: String?,
        val bitmap: Bitmap?,
    ) {
        companion object {
            /** What the app [pkg] says in [md], less anything in it that cannot be unpacked. */
            fun of(pkg: String, md: MediaMetadata?, withArt: Boolean): About {
                if (md == null) return About(null, null, null, null, null, null, null)
                // The first look inside unpacks it all. After one that fails, what came before the fault can still be read.
                unpacked(pkg) { md.size() }
                fun text(key: String): String? = unpacked(pkg) { md.getString(key) }
                fun words(key: String): String? = text(key)?.takeIf { it.isNotBlank() }
                fun picture(key: String): Bitmap? = unpacked(pkg) { md.getBitmap(key) }
                val title = words(MediaMetadata.METADATA_KEY_DISPLAY_TITLE) ?: words(MediaMetadata.METADATA_KEY_TITLE)
                val album = words(MediaMetadata.METADATA_KEY_ALBUM)
                val subtitle = words(MediaMetadata.METADATA_KEY_DISPLAY_SUBTITLE) ?: words(MediaMetadata.METADATA_KEY_ARTIST) ?: album
                val durationMs = unpacked(pkg) { md.getLong(MediaMetadata.METADATA_KEY_DURATION) }?.takeIf { it > 0 }
                if (!withArt) return About(title, subtitle, album, durationMs, null, null, null)
                val bitmap = picture(MediaMetadata.METADATA_KEY_ART)
                    ?: picture(MediaMetadata.METADATA_KEY_ALBUM_ART)
                    ?: picture(MediaMetadata.METADATA_KEY_DISPLAY_ICON)
                    ?: return About(title, subtitle, album, durationMs, null, ART_URIS.firstNotNullOfOrNull(::words), null)
                // Keyed on what the metadata says, not the bitmap object: every fetch is a fresh copy.
                val described = listOf(
                    title,
                    text(MediaMetadata.METADATA_KEY_MEDIA_ID),
                    text(MediaMetadata.METADATA_KEY_ARTIST),
                    text(MediaMetadata.METADATA_KEY_ALBUM),
                    text(MediaMetadata.METADATA_KEY_ART_URI),
                    text(MediaMetadata.METADATA_KEY_ALBUM_ART_URI),
                    text(MediaMetadata.METADATA_KEY_DISPLAY_ICON_URI),
                ).joinToString("\u0000") { it.orEmpty() }
                val key = (described + bitmap.width + "x" + bitmap.height).hashCode().toUInt().toString(16)
                return About(title, subtitle, album, durationMs, key, null, bitmap)
            }

            private val ART_URIS = listOf(
                MediaMetadata.METADATA_KEY_ART_URI,
                MediaMetadata.METADATA_KEY_ALBUM_ART_URI,
                MediaMetadata.METADATA_KEY_DISPLAY_ICON_URI,
            )
        }
    }

    /** The value held, or else [read]'s, unless a callback set one meanwhile. */
    private fun <T : Any> AtomicReference<T?>.orRead(read: () -> T): T =
        get() ?: read().let { if (compareAndSet(null, it)) it else get() ?: it }

    private companion object {
        const val TAG = "LoungeMedia"
        /** How many fetched pictures are kept from the cache's clear-out. */
        const val KEPT_ART = 32

        /** What a seek command starts with, before its place in milliseconds. */
        const val SEEK = "seek="

        /** What [read] unpacks of what the app [pkg] sent, or null, with the reason in the log, where that fails. */
        inline fun <T : Any> unpacked(pkg: String, read: () -> T?): T? =
            runCatching(read).onFailure { Log.w(TAG, "something from the session of $pkg could not be read", it) }.getOrNull()
    }
}

/** How many titles after the one playing are told. */
private const val UP_NEXT = 3

/** What a session has lined up, each thing by its id in the queue and its title, blank where it has none. */
internal class SessionQueue(val items: List<Pair<Long, String>>) {
    /**
     * Where in the queue the one playing is, or null when that cannot be told. It is found by
     * its id where the app says one, and otherwise by its [title] where only one thing has it.
     */
    fun at(active: Long?, title: String?): Int? {
        if (active != null && active != MediaSession.QueueItem.UNKNOWN_ID.toLong()) return items.indexOfFirst { it.first == active }.takeIf { it >= 0 }
        if (title.isNullOrBlank()) return null
        val first = items.indexOfFirst { it.second == title }
        return first.takeIf { it >= 0 && items.indexOfLast { item -> item.second == title } == it }
    }

    /** The titles that follow the one at [at], the nearest first. */
    fun after(at: Int): List<String> = items.asSequence().drop(at + 1).map { it.second }.filter { it.isNotBlank() }.take(UP_NEXT).toList()

    companion object {
        /** The queue an app gave, less anything in it that cannot be unpacked. */
        fun of(queue: List<MediaSession.QueueItem>?): SessionQueue =
            SessionQueue(queue.orEmpty().mapNotNull { item -> runCatching { item.queueId to item.description?.title?.toString().orEmpty() }.getOrNull() })
    }
}

/**
 * Tells what plays next from a queue for as long as the queue is seen to be played in its
 * order. Some apps list a queue in one order and play it in another, as when shuffling.
 */
internal class QueueFollowing {
    private var items: List<Pair<Long, String>>? = null
    private var was: Int? = null
    private var inOrder = true

    /** The titles after the one playing, or none while the queue is not being played in its order. */
    fun next(queue: SessionQueue, active: Long?, title: String?): List<String> {
        val at = queue.at(active, title)
        if (queue.items != items) {
            items = queue.items
            inOrder = true
        } else {
            val before = was
            // A step on to the next is in order, a step back says nothing, and a jump is not.
            if (at != null && before != null && at != before && at != before - 1) inOrder = at == before + 1
        }
        if (at != null) was = at
        return if (at != null && inOrder) queue.after(at) else emptyList()
    }
}
