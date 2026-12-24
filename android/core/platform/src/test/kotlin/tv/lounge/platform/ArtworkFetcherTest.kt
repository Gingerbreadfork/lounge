package tv.lounge.platform

import kotlinx.coroutines.runBlocking
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

/** A picture that cannot be kept is no picture, whatever stopped it. */
@RunWith(RobolectricTestRunner::class)
class ArtworkFetcherTest {
    @get:Rule val folder = TemporaryFolder()

    @Test
    fun aFolderThatTakesNoFileGivesNoPictureAndDoesNotThrow() = runBlocking {
        // A file stands where the folder should be, as a full disk refuses a new file.
        val blocked = folder.newFile("art")
        val fetcher = ArtworkFetcher(RuntimeEnvironment.getApplication(), blocked)
        assertNull(fetcher.fetch("https://pictures.example/poster.jpg"))
    }

    @Test
    fun theLogNamesTheServerAndNothingAfterIt() {
        val fetcher = ArtworkFetcher(RuntimeEnvironment.getApplication(), folder.newFolder("art"))
        assertEquals("https://nas.example:8096", fetcher.forTheLog("https://nas.example:8096/Items/7/Images/Primary?api_key=secret"))
        assertEquals("http://tv.example", fetcher.forTheLog("http://user:pass@tv.example/logo/user/pass/5.png"))
        assertEquals("content://android.media.tv", fetcher.forTheLog("content://android.media.tv/channel/5/logo"))
        assertEquals("file", fetcher.forTheLog("file:///data/user/0/tv.lounge/files/art/x.png"))
    }

    @Test
    fun theFolderKeepsWithinItsBytesByLettingTheOldestUnnamedPicturesGo() {
        val dir = folder.newFolder("kept")
        val fetcher = ArtworkFetcher(RuntimeEnvironment.getApplication(), dir)
        val now = System.currentTimeMillis()
        // Five pictures of a thousand bytes, the first the oldest, all young enough to be kept by age.
        val files = (1..5).map { n -> File(dir, "p$n").apply { writeBytes(ByteArray(1_000)); setLastModified(now - (6 - n) * 3_600_000L) } }
        // One fetched a moment ago, which no row names yet.
        File(dir, "fresh").apply { writeBytes(ByteArray(1_000)); setLastModified(now - 1_000L) }
        fetcher.prune(keep = listOf(files[0].path), mostBytes = 3_500)
        // The one a row still names stays though it is the oldest, and so does the one just fetched. Of the others the oldest go.
        assertEquals(listOf("fresh", "p1", "p5"), dir.list()!!.sorted())
        fetcher.prune(keep = emptyList())
        assertEquals(listOf("fresh", "p1", "p5"), dir.list()!!.sorted())
        // With room for none of them, the one just fetched is still spared.
        fetcher.prune(keep = listOf(files[0].path), mostBytes = 500)
        assertEquals(listOf("fresh", "p1"), dir.list()!!.sorted())
    }
}
