package tv.lounge.feature.home.screensaver

import android.graphics.Bitmap
import android.view.Display
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import coil3.ImageLoader
import coil3.SingletonImageLoader
import coil3.asImage
import coil3.decode.DecodeResult
import coil3.decode.Decoder
import java.io.File
import org.junit.After
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.shadows.ShadowDisplayManager
import tv.lounge.core.CoreClient
import tv.lounge.core.Wallpaper
import tv.lounge.design.LoungeTheme
import tv.lounge.feature.home.ShownCore
import tv.lounge.feature.home.WITHIN_MS
import tv.lounge.feature.home.testSnapshot

/** Which picture the screensaver names when one of its files cannot be read. */
@RunWith(RobolectricTestRunner::class)
class AmbientPicturesTest {
    @get:Rule val rule = createComposeRule()

    private val cache: File get() = RuntimeEnvironment.getApplication().cacheDir

    /** Any file that can be read is a picture here, since nothing decodes one off a TV. */
    @Before
    fun readFilesAsPictures() {
        val context = RuntimeEnvironment.getApplication()
        val reads = Decoder.Factory { result, _, _ ->
            Decoder {
                result.source.source().readByteArray()
                DecodeResult(Bitmap.createBitmap(8, 8, Bitmap.Config.ARGB_8888).asImage(), false)
            }
        }
        SingletonImageLoader.setUnsafe(ImageLoader.Builder(context).components { add(reads) }.build())
    }

    @After
    fun forgetTheLoader() = SingletonImageLoader.reset()

    private fun wallpaper(title: String, there: Boolean): Wallpaper {
        val file = File(cache, "$title.png")
        if (there) file.writeText(title)
        return Wallpaper(file.path, title, null, "Pictures", false)
    }

    private fun named(title: String) = rule.onAllNodes(hasText(title)).fetchSemanticsNodes().isNotEmpty()

    @Test
    fun aPictureWhoseFileIsGoneIsNotNamed() {
        val pictures = listOf(wallpaper("Gone", false), wallpaper("There", true), wallpaper("Lost", true), wallpaper("After", true))
        val core = CoreClient(ShownCore(testSnapshot().copy(wallpapers = pictures)))
        rule.setContent { LoungeTheme { AmbientScreen(core, rememberAmbientRoom(core), preview = true) } }
        rule.waitUntil(WITHIN_MS) { named("There") }
        rule.onNodeWithText("Gone").assertDoesNotExist()
        // One that goes while the screensaver is up is passed over at its turn.
        File(cache, "Lost.png").delete()
        rule.mainClock.advanceTimeBy(SLIDE_MS)
        rule.waitUntil(WITHIN_MS) { named("After") }
        rule.onNodeWithText("Lost").assertDoesNotExist()
    }

    @Test
    fun aPictureThePanelCannotReadIsNotNamed() {
        // A panel with more pixels than the window draws the pictures itself.
        ShadowDisplayManager.changeDisplay(Display.DEFAULT_DISPLAY, "w3840dp-h2160dp-land")
        val core = CoreClient(ShownCore(testSnapshot().copy(wallpapers = listOf(wallpaper("Gone", false), wallpaper("Lost", false)))))
        rule.setContent { LoungeTheme { AmbientScreen(core, rememberAmbientRoom(core), preview = true) } }
        repeat(20) {
            rule.mainClock.advanceTimeBy(100)
            Thread.sleep(20)
            rule.waitForIdle()
        }
        rule.onNodeWithText("Gone").assertDoesNotExist()
        rule.onNodeWithText("Lost").assertDoesNotExist()
    }
}
