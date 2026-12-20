package tv.lounge.feature.home.about

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import tv.lounge.design.LoungeTheme
import tv.lounge.update.Version
import java.io.File
import java.time.LocalDate

/** What's new: how a release's notes are read, the notes the app carries, and the sheet that shows them. */
@OptIn(ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
class WhatsNewTest {
    @get:Rule val rule = createComposeRule()

    private val written = """
        <!-- released 2026-12-01 -->

        A release about the remote. A button you never use
        can be given a new job.

        ## What's new

        **Remote buttons.** A button can open an app, with `no key codes` to look up, see [the guide](https://example.org/guide).

        **Good to know:** Some TVs keep a button to themselves, *for example* the Netflix one.

        ## What's fixed

        - **Plex** and **Emby**: resume points come back.
        - A bare link no longer leads nowhere.

        **Full Changelog**: https://github.com/example/lounge/compare/v0.9.6...v0.9.7
    """.trimIndent()

    @Test
    fun notesAreReadFromTheMarksTheyAreWrittenWith() {
        val notes = parseNotes("0.9.7", written)
        assertEquals(LocalDate.of(2026, 12, 1), notes.released)
        assertEquals("A release about the remote. A button you never use can be given a new job.", notes.opening)
        val said = notes.blocks.map {
            when (it) {
                is NoteBlock.Heading -> "# ${it.text}"
                is NoteBlock.Entry -> listOfNotNull(it.lead?.let { lead -> "[$lead]" }, it.text).joinToString(" ")
            }
        }
        assertEquals(
            listOf(
                "A release about the remote. A button you never use can be given a new job.",
                "# What's new",
                "[Remote buttons] A button can open an app, with no key codes to look up, see the guide.",
                "[Good to know] Some TVs keep a button to themselves, for example the Netflix one.",
                "# What's fixed",
                "Plex and Emby: resume points come back.",
                "A bare link no longer leads nowhere.",
            ),
            said,
        )
        // Bold words that do not end a sentence are no heading for their paragraph, and stay bold in it.
        val plex = notes.blocks[5] as NoteBlock.Entry
        assertNull(plex.lead)
        assertTrue(plex.listed)
        assertEquals(listOf("Plex", "Emby"), plex.spans.filter { it.strong }.map { it.text })
        val buttons = notes.blocks[2] as NoteBlock.Entry
        assertEquals(listOf("no key codes"), buttons.spans.filter { it.code }.map { it.text })
        assertEquals(listOf("for example"), (notes.blocks[3] as NoteBlock.Entry).spans.filter { it.emphasis }.map { it.text })
    }

    @Test
    fun notesWithNothingInThemAndNotesThatOpenOnAListAreReadToo() {
        assertEquals(ReleaseNotes("1.0.0", null, emptyList()), parseNotes("1.0.0", "\n**Full Changelog**: https://github.com/example/lounge/compare/v0.9.9...v1.0.0\n"))
        val listed = parseNotes("1.0.1", "- One thing\n  that runs on.\n- Another.\n")
        assertNull("a list is not what the release is about", listed.opening)
        assertEquals(listOf("One thing that runs on.", "Another."), listed.blocks.map { (it as NoteBlock.Entry).text })
        assertEquals("0.9.7", plainVersion("0.9.7-debug"))
    }

    @Test
    fun theAppCarriesNotesForItsOwnVersionAndEveryFileReads() {
        val folder = File("../../app/src/main/assets/$NOTES_FOLDER")
        val files = folder.listFiles { file -> file.name.endsWith(".md") }.orEmpty()
        val name = Regex("""versionName = "(.+)"""").find(File("../../app/build.gradle.kts").readText())!!.groupValues[1]
        assertTrue("${folder.path} has no notes for $name, the version the app is built as", files.any { it.name == "$name.md" })
        for (file in files) {
            val version = file.name.removeSuffix(".md")
            assertNotNull("${file.name} is not named by a version", Version.parse(version))
            val notes = parseNotes(version, file.readText())
            assertNotNull("${file.name} does not say when it was released", notes.released)
            assertTrue("${file.name} says nothing", notes.blocks.any { it is NoteBlock.Entry })
            val links = Regex("""https?://\w""").containsMatchIn(notes.blocks.filterIsInstance<NoteBlock.Entry>().joinToString { it.text })
            assertTrue("${file.name} still carries a link, which a TV cannot follow", !links)
        }
    }

    private val opened = ArrayList<String>()

    private fun show(english: Boolean = true, current: Boolean = true, returnTo: String? = null, waiting: ReleaseNotes? = null) {
        val earlier = listOf(parseNotes("0.9.6", "<!-- released 2026-11-28 -->\n\nA release about pop-ups.\n"), parseNotes("0.9.5", "- Only a list.\n"))
        rule.setContent {
            LoungeTheme {
                val first = FocusRequester()
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    WhatsNewContent(
                        notes = parseNotes("0.9.7", written),
                        asked = "0.9.7",
                        current = current,
                        installed = true,
                        waiting = waiting,
                        earlier = if (current) earlier else emptyList(),
                        english = english,
                        onRelease = { opened += it },
                        firstFocus = first,
                        returnTo = returnTo,
                    )
                }
                androidx.compose.runtime.LaunchedEffect(Unit) { first.requestFocus() }
            }
        }
        rule.waitForIdle()
    }

    private fun press(key: Key) {
        rule.onNode(isFocused()).performKeyInput { pressKey(key) }
        rule.waitForIdle()
    }

    @Test
    fun theRemoteStepsThroughTheNotesAndOpensAnEarlierRelease() {
        show()
        // The sheet's own title, and the heading the notes carry over what they brought.
        rule.onAllNodes(hasText("What's new")).assertCountEquals(2)
        rule.onNode(hasText("Lounge 0.9.7", substring = true)).assertExists()
        rule.onNode(hasText("Release notes are only available in English.")).assertDoesNotExist()
        rule.onNode(isFocused()).assert(hasText("A release about the remote. A button you never use can be given a new job."))
        press(Key.DirectionDown)
        rule.onNode(isFocused()).assert(hasText("Remote buttons"))
        repeat(4) { press(Key.DirectionDown) }
        rule.onNode(isFocused()).assert(hasAnyDescendant(hasText("Lounge 0.9.6")) and hasAnyDescendant(hasText("A release about pop-ups.")))
        press(Key.DirectionCenter)
        assertEquals(listOf("0.9.6"), opened)
        press(Key.DirectionDown)
        rule.onNode(isFocused()).assert(hasAnyDescendant(hasText("Lounge 0.9.5")))
    }

    @Test
    fun comingBackFromAnEarlierReleaseLandsOnItsRow() {
        show(returnTo = "0.9.5")
        rule.onNode(isFocused()).assert(hasAnyDescendant(hasText("Lounge 0.9.5")))
    }

    @Test
    fun anotherLanguageIsToldTheNotesAreInEnglishAndAnEarlierReleaseStandsAlone() {
        show(english = false, current = false)
        rule.onNode(hasText("Release notes are only available in English.")).assertExists()
        rule.onNode(hasText("Earlier versions")).assertDoesNotExist()
        rule.onNode(hasText("Lounge 0.9.7")).assertExists()
    }

    @Test
    fun aReleaseNotInstalledYetIsListedOverTheEarlierOnes() {
        show(waiting = parseNotes("0.9.8", "What comes next.\n"))
        rule.onNode(hasText("Waiting to be installed")).assertExists()
        repeat(5) { press(Key.DirectionDown) }
        rule.onNode(isFocused()).assert(hasAnyDescendant(hasText("Lounge 0.9.8")) and hasAnyDescendant(hasText("What comes next.")))
        press(Key.DirectionCenter)
        assertEquals(listOf("0.9.8"), opened)
    }
}
