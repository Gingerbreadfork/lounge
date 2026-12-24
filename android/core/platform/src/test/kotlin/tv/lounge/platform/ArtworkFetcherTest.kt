package tv.lounge.platform

import kotlinx.coroutines.runBlocking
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
}
