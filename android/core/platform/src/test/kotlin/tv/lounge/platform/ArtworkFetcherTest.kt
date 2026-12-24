package tv.lounge.platform

import kotlinx.coroutines.runBlocking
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
}
