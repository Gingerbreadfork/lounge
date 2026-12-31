package tv.lounge.collector.media

import android.content.Context
import android.graphics.Bitmap
import android.media.MediaMetadata
import android.media.session.MediaController
import android.media.session.MediaSession
import android.media.session.MediaSessionManager
import android.media.session.PlaybackState
import android.os.Looper
import android.os.Parcel
import android.provider.Settings
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelChildren
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.shadows.ShadowMediaController
import tv.lounge.core.PlaybackStatus
import tv.lounge.core.SessionRecord
import java.io.File
import java.time.Duration

/** What the collector reports as a session's callbacks arrive. */
@RunWith(RobolectricTestRunner::class)
class SessionCallbacksTest {
    private val context: Context = RuntimeEnvironment.getApplication()
    private val artDir = File(context.cacheDir, "sessions")

    @Before
    fun allowAccess() {
        Settings.Secure.putString(
            context.contentResolver,
            "enabled_notification_listeners",
            "${context.packageName}/${NowPlayingListener::class.java.name}",
        )
    }

    private fun track(title: String, art: Boolean = false) = MediaMetadata.Builder()
        .putString(MediaMetadata.METADATA_KEY_TITLE, title)
        .apply { if (art) putBitmap(MediaMetadata.METADATA_KEY_ART, Bitmap.createBitmap(4, 4, Bitmap.Config.ARGB_8888)) }
        .build()

    private fun state(state: Int) = PlaybackState.Builder().setState(state, 0, 1f).build()

    private fun session(pkg: String, metadata: MediaMetadata? = null, state: PlaybackState? = null): ShadowMediaController {
        val controller = MediaController(context, MediaSession(context, pkg).sessionToken)
        shadowOf(context.getSystemService(MediaSessionManager::class.java)).addController(controller)
        return shadowOf(controller).apply {
            setPackageName(pkg)
            setMetadata(metadata)
            setPlaybackState(state)
        }
    }

    /** Collects the sessions; each call of the result gives the next publication. */
    private fun CoroutineScope.collecting(withArt: Boolean): suspend () -> List<SessionRecord> {
        val out = Channel<List<SessionRecord>>(Channel.UNLIMITED)
        launch(start = CoroutineStart.UNDISPATCHED) {
            MediaSessionsCollector(context).sessions(withArt).collect { out.send(it) }
        }
        // Callbacks arrive on the main looper.
        return {
            shadowOf(Looper.getMainLooper()).idle()
            withTimeout(5_000) { out.receive() }
        }
    }

    @Test
    fun eachRecordFollowsWhatTheCallbacksSaid() = runBlocking {
        val shadow = session("films.app", track("First"), state(PlaybackState.STATE_PLAYING))
        val next = collecting(withArt = false)

        next().single().let {
            assertEquals("First", it.title)
            assertEquals(PlaybackStatus.PLAYING, it.status)
        }
        // A change of state is reported with the metadata already heard, not what the session holds now.
        shadow.setMetadata(track("Not asked for"))
        shadow.executeOnPlaybackStateChanged(state(PlaybackState.STATE_PAUSED))
        next().single().let {
            assertEquals("First", it.title)
            assertEquals(PlaybackStatus.PAUSED, it.status)
        }
        shadow.executeOnMetadataChanged(track("Second"))
        next().single().let {
            assertEquals("Second", it.title)
            assertEquals(PlaybackStatus.PAUSED, it.status)
        }
        shadow.executeOnSessionDestroyed()
        assertEquals(PlaybackStatus.STOPPED, next().single().status)
        coroutineContext.cancelChildren()
    }

    @Test
    fun aSessionSaysWhetherItCanBeSought() = runBlocking {
        val song = MediaMetadata.Builder().putString(MediaMetadata.METADATA_KEY_TITLE, "Second").putLong(MediaMetadata.METADATA_KEY_DURATION, 200_000).build()
        fun playing(actions: Long) = PlaybackState.Builder().setState(PlaybackState.STATE_PLAYING, 0, 1f).setActions(actions).build()
        val shadow = session("music.app", song, playing(PlaybackState.ACTION_PLAY_PAUSE))
        val next = collecting(withArt = false)
        assertEquals(false, next().single().canSeek)
        shadow.executeOnPlaybackStateChanged(playing(PlaybackState.ACTION_PLAY_PAUSE or PlaybackState.ACTION_SEEK_TO))
        assertEquals(true, next().single().canSeek)
        // Something with no length has no place to move to.
        shadow.executeOnMetadataChanged(MediaMetadata.Builder().putString(MediaMetadata.METADATA_KEY_TITLE, "Live").build())
        assertEquals(false, next().single().canSeek)
        coroutineContext.cancelChildren()
    }

    @Test
    fun aSeekIsSentOnlyWithAPlaceThatCanBeOne() {
        session("music.app", track("First"), state(PlaybackState.STATE_PLAYING))
        val collector = MediaSessionsCollector(context)
        assertEquals(true, collector.send("music.app", "seek=5000"))
        assertEquals(true, collector.send("music.app", "seek=0"))
        assertEquals(false, collector.send("music.app", "seek=-1"))
        assertEquals(false, collector.send("music.app", "seek=soon"))
        assertEquals(false, collector.send("music.app", "seek="))
        assertEquals(false, collector.send("music.app", "jump"))
        assertEquals(false, collector.send("other.app", "seek=5000"))
    }

    private val unknown = MediaSession.QueueItem.UNKNOWN_ID.toLong()

    @Test
    fun aQueueNamesTheFewThingsThatFollowTheOnePlaying() {
        val queue = SessionQueue(listOf(1L to "First", 2L to "Second", 3L to "Third", 4L to "", 5L to "Fifth", 6L to "Sixth", 7L to "Seventh"))
        fun next(active: Long?, title: String?) = QueueFollowing().next(queue, active, title)
        assertEquals(listOf("Third", "Fifth", "Sixth"), next(2, "Second"))
        // An app that does not say which is playing is found by its title.
        assertEquals(listOf("Third", "Fifth", "Sixth"), next(null, "Second"))
        assertEquals(listOf("Third", "Fifth", "Sixth"), next(unknown, "Second"))
        assertEquals(listOf("Seventh"), next(6, "Something else"))
        // One with no title is still found by its id.
        assertEquals(listOf("Fifth", "Sixth", "Seventh"), next(4, null))
        // The last has nothing after it, and one that cannot be found says nothing of the rest.
        assertEquals(emptyList<String>(), next(7, "Seventh"))
        assertEquals(emptyList<String>(), next(99, "Second"))
        assertEquals(emptyList<String>(), next(null, "Not in the queue"))
        assertEquals(emptyList<String>(), QueueFollowing().next(SessionQueue(emptyList()), 1, "First"))
    }

    @Test
    fun aTitleTwoThingsShareDoesNotSayWhichIsPlaying() {
        val queue = SessionQueue(listOf(1L to "Intro", 2L to "Song", 3L to "Intro", 4L to "Last"))
        assertEquals(emptyList<String>(), QueueFollowing().next(queue, unknown, "Intro"))
        assertEquals(listOf("Last"), QueueFollowing().next(queue, 3, "Intro"))
    }

    @Test
    fun theOnePlayingIsFoundFarIntoALongQueue() {
        val queue = SessionQueue(List(5_000) { it.toLong() to "Song $it" })
        assertEquals(listOf("Song 4001", "Song 4002", "Song 4003"), QueueFollowing().next(queue, 4_000, "Song 4000"))
    }

    @Test
    fun aQueuePlayedOutOfItsOrderStopsBeingTold() {
        val queue = SessionQueue(List(8) { it.toLong() to "Song $it" })
        val following = QueueFollowing()
        assertEquals(listOf("Song 1", "Song 2", "Song 3"), following.next(queue, 0, "Song 0"))
        // The same report again changes nothing, and neither does a step on or a step back.
        assertEquals(listOf("Song 1", "Song 2", "Song 3"), following.next(queue, 0, "Song 0"))
        assertEquals(listOf("Song 2", "Song 3", "Song 4"), following.next(queue, 1, "Song 1"))
        assertEquals(listOf("Song 1", "Song 2", "Song 3"), following.next(queue, 0, "Song 0"))
        // A jump says the queue is not played in its order.
        assertEquals(emptyList<String>(), following.next(queue, 5, "Song 5"))
        assertEquals(emptyList<String>(), following.next(queue, 2, "Song 2"))
        assertEquals(emptyList<String>(), following.next(queue, 1, "Song 1"))
        // A step on to the next says it is again.
        assertEquals(listOf("Song 3", "Song 4", "Song 5"), following.next(queue, 2, "Song 2"))
        // A new queue is taken at its word.
        following.next(queue, 6, "Song 6")
        assertEquals(listOf("Other 1"), following.next(SessionQueue(listOf(0L to "Other 0", 1L to "Other 1")), 0, "Other 0"))
    }

    @Test
    fun aSessionWithNothingToSayIsNotReadAgain() = runBlocking {
        val films = session("films.app")
        val music = session("music.app")
        val next = collecting(withArt = false)
        assertEquals(2, next().size)

        for (s in listOf(films, music)) {
            s.setMetadata(track("Unheard"))
            s.setPlaybackState(state(PlaybackState.STATE_PLAYING))
        }
        films.executeOnPlaybackStateChanged(state(PlaybackState.STATE_PAUSED))
        val records = next().associateBy { it.`package` }
        assertNull(records.getValue("films.app").title)
        assertEquals(PlaybackStatus.PAUSED, records.getValue("films.app").status)
        assertNull(records.getValue("music.app").title)
        assertEquals(PlaybackStatus.STOPPED, records.getValue("music.app").status)
        coroutineContext.cancelChildren()
    }

    @Test
    fun artIsWrittenFromTheCallbackAndAgainOnlyForTheSameTrack() = runBlocking {
        val shadow = session("music.app", state = state(PlaybackState.STATE_PLAYING))
        val next = collecting(withArt = true)
        assertNull(next().single().artPath)

        // The session itself still holds no metadata, so the picture can only come from the callback.
        shadow.executeOnMetadataChanged(track("First", art = true))
        val path = next().single().artPath
        assertNotNull(path)
        assertTrue(File(path!!).exists())

        // Cleared away while the process lives, it is written again from a fresh read.
        artDir.deleteRecursively()
        shadow.setMetadata(track("First", art = true))
        shadow.executeOnPlaybackStateChanged(state(PlaybackState.STATE_PAUSED))
        assertEquals(path, next().single().artPath)
        assertTrue(File(path).exists())

        // A fresh read that has moved on to another track does not stand in for the first.
        File(path).delete()
        shadow.setMetadata(track("Second", art = true))
        shadow.executeOnPlaybackStateChanged(state(PlaybackState.STATE_PLAYING))
        assertNull(next().single().artPath)
        assertFalse(File(path).exists())
        assertEquals(0, artDir.listFiles()?.size ?: 0)
        coroutineContext.cancelChildren()
    }

    @Test
    fun twoSessionsOfOneAppKeepTheirOwnArt() = runBlocking {
        val first = session("music.app", track("First", art = true), state(PlaybackState.STATE_PLAYING))
        session("music.app", track("Second", art = true), state(PlaybackState.STATE_PAUSED))
        val next = collecting(withArt = true)
        val paths = next().map { it.artPath }
        assertEquals(2, paths.filterNotNull().distinct().size)

        first.executeOnPlaybackStateChanged(state(PlaybackState.STATE_PAUSED))
        assertEquals(paths, next().map { it.artPath })
        paths.forEach { assertTrue(File(it!!).exists()) }
        coroutineContext.cancelChildren()
    }

    @Test
    fun aRewindingSessionStopsAtTheStart() = runBlocking {
        session("films.app", state = PlaybackState.Builder().setState(PlaybackState.STATE_REWINDING, 1_000, -1f).build())
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(10))
        assertEquals(0L, collecting(withArt = false)().single().positionMs)
        coroutineContext.cancelChildren()
    }

    /**
     * Metadata still packed as it was sent, whose [title] can be unpacked and the value after it
     * cannot. It fails at the first read, as on versions of Android that unpack nothing before that.
     */
    private fun broken(title: String): MediaMetadata {
        val parcel = Parcel.obtain()
        parcel.writeInt(0)
        parcel.writeInt(BUNDLE_MAGIC)
        parcel.writeInt(2)
        parcel.writeString(MediaMetadata.METADATA_KEY_TITLE)
        parcel.writeValue(title)
        parcel.writeString(MediaMetadata.METADATA_KEY_ARTIST)
        parcel.writeInt(NO_SUCH_TYPE)
        val end = parcel.dataPosition()
        parcel.setDataPosition(0)
        parcel.writeInt(end - 8)
        parcel.setDataPosition(0)
        return track(title).also { metadata ->
            MediaMetadata::class.java.getDeclaredField("mBundle").apply { isAccessible = true }.set(metadata, parcel.readBundle())
        }
    }

    /** Collects on a thread of its own, so a collection that fails says so. Each call gives the next publication. */
    private fun collectingApart(): Pair<Job, suspend () -> List<SessionRecord>> {
        val out = Channel<List<SessionRecord>>(Channel.UNLIMITED)
        val job = CoroutineScope(Dispatchers.Default).launch {
            out.close(runCatching { MediaSessionsCollector(context).sessions().collect { out.send(it) } }.exceptionOrNull())
        }
        return job to {
            withTimeout(5_000) {
                var next = out.tryReceive()
                while (next.isFailure && !next.isClosed) {
                    shadowOf(Looper.getMainLooper()).idle()
                    delay(10)
                    next = out.tryReceive()
                }
                next.getOrThrow()
            }
        }
    }

    @Test
    fun metadataThatCannotBeUnpackedCostsItsSessionOnlyThat() = runBlocking {
        val films = session("films.app", broken("First"), state(PlaybackState.STATE_PLAYING))
        val music = session("music.app", track("Song"), state(PlaybackState.STATE_PAUSED))
        val (job, next) = collectingApart()

        next().associateBy { it.`package` }.let {
            assertEquals("First", it.getValue("films.app").title)
            assertNull(it.getValue("films.app").subtitle)
            assertEquals(PlaybackStatus.PLAYING, it.getValue("films.app").status)
            assertEquals("Song", it.getValue("music.app").title)
        }
        films.executeOnMetadataChanged(broken("Second"))
        assertEquals("Second", next().first { it.`package` == "films.app" }.title)
        music.executeOnMetadataChanged(track("Next song"))
        assertEquals("Next song", next().first { it.`package` == "music.app" }.title)
        job.cancel()
    }

    @Test
    fun aCallbackWithMetadataThatCannotBeUnpackedDoesNotThrow() = runBlocking {
        val shadow = session("films.app", track("First"), state(PlaybackState.STATE_PLAYING))
        val (job, next) = collectingApart()
        assertEquals("First", next().single().title)
        shadow.executeOnMetadataChanged(broken("Second"))
        assertEquals("Second", next().single().title)
        job.cancel()
    }

    @Test
    fun sessionsAreAttachedAndLetGoOnTheMainThread() = runBlocking {
        val shadow = session("films.app", track("First"), state(PlaybackState.STATE_PLAYING))
        val main = shadowOf(Looper.getMainLooper())
        val out = Channel<List<SessionRecord>>(Channel.UNLIMITED)
        val job = CoroutineScope(Dispatchers.Default).launch {
            MediaSessionsCollector(context).sessions(withArt = false).collect { out.send(it) }
        }

        // The main looper is held, so nothing is attached or published yet.
        assertNull(withTimeoutOrNull(300) { out.receive() })
        assertTrue(shadow.callbacks.isEmpty())
        main.idle()
        assertEquals("First", withTimeout(5_000) { out.receive() }.single().title)
        assertEquals(1, shadow.callbacks.size)

        // Cancelled from another thread, the callback is let go only once the main looper runs.
        withContext(Dispatchers.Default) { job.cancel() }
        assertEquals(1, shadow.callbacks.size)
        withTimeout(5_000) {
            while (!job.isCompleted) {
                main.idle()
                delay(10)
            }
        }
        assertTrue(shadow.callbacks.isEmpty())
    }

    private companion object {
        /** What a packed bundle starts with, after its length. */
        const val BUNDLE_MAGIC = 0x4C444E42
        const val NO_SUCH_TYPE = 9_999
    }
}
