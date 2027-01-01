package tv.lounge.feature.home

import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.assertIsNotDisplayed
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.unit.dp
import java.util.Locale
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import tv.lounge.core.Guide
import tv.lounge.core.GuideChannel
import tv.lounge.core.GuideProgramme
import tv.lounge.core.Tile
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.platform.Prefs
import tv.lounge.feature.home.apps.AllAppsScreen
import tv.lounge.feature.home.apps.Pinyin
import tv.lounge.feature.home.apps.PinyinInitials
import tv.lounge.feature.home.apps.arrange
import tv.lounge.feature.home.apps.letterOf
import tv.lounge.feature.home.apps.nameOrder
import tv.lounge.feature.home.apps.railOf
import tv.lounge.feature.home.tv.GuideSheet

/**
 * Overlays keep the d-pad inside them, close with Back and hand focus back to what opened them,
 * and a tile that leaves hands focus to its neighbour (DESIGN.md §6.4).
 */
@OptIn(ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
class OverlayFocusTest {
    @get:Rule val rule = createComposeRule()

    private fun press(key: Key) {
        rule.onNode(isFocused()).performKeyInput { pressKey(key) }
        rule.waitForIdle()
    }

    @Test
    fun theTileMenuKeepsFocusAndGivesItBackToItsTile() {
        val tile = FocusRequester()
        var open by mutableStateOf(true)
        rule.setContent {
            LoungeTheme {
                Box(Modifier.fillMaxSize()) {
                    Box(Modifier.offset(96.dp, 300.dp).size(384.dp, 216.dp).testTag("tile").focusRequester(tile).focusable())
                    Box(Modifier.offset(96.dp, 80.dp).size(200.dp, 56.dp).testTag("above").focusable())
                    if (open) {
                        TileMenuPopover(
                            tile = testTile("app:tv.a", "Alpha"),
                            anchor = Rect(96f, 300f, 480f, 516f),
                            items = listOf(
                                MenuItem(PinWords.PIN_STAGE, LoungeIcons.Pin) {},
                                MenuItem(tv.lounge.design.R.string.common_hide, LoungeIcons.Hide) {},
                            ),
                            visibleState = MutableTransitionState(true),
                            onDismiss = {
                                open = false
                                tile.requestFocus()
                            },
                        )
                    }
                }
            }
        }
        rule.waitForIdle()
        rule.onNode(isFocused()).assert(hasText("Pin to the Stage"))
        // Up from the first item and Left out of the menu both stay in it.
        press(Key.DirectionUp)
        press(Key.DirectionLeft)
        rule.onNode(isFocused()).assert(hasText("Pin to the Stage"))
        press(Key.DirectionDown)
        rule.onNode(isFocused()).assert(hasText("Hide"))
        press(Key.Back)
        rule.onNodeWithTag("tile").assertIsFocused()
    }

    @Test
    fun theMenuKeyThatOpenedTheMenuClosesItAndChoosesNothing() {
        var closed = 0
        var chosen = 0
        rule.setContent {
            LoungeTheme {
                Box(Modifier.fillMaxSize()) {
                    TileMenuPopover(
                        tile = testTile("app:tv.a", "Alpha"),
                        anchor = Rect(96f, 300f, 480f, 516f),
                        items = listOf(MenuItem(PinWords.PIN_STAGE, LoungeIcons.Pin) { chosen++ }),
                        visibleState = MutableTransitionState(true),
                        onDismiss = { closed++ },
                    )
                }
            }
        }
        rule.waitForIdle()
        press(Key.Menu)
        assertEquals(1 to 0, closed to chosen)
    }

    private val openRows = listOf(
        PinWords.PIN_STAGE,
        tv.lounge.design.R.string.common_hide,
        R.string.tile_menu_groups,
        R.string.tile_menu_rename,
        PinWords.HIDE_ROW,
        R.string.tile_menu_move_left,
        R.string.tile_menu_app_info,
        R.string.tile_menu_play_store,
        R.string.tile_menu_uninstall,
    )

    /**
     * Opens a menu of [rows] rows beside a tile whose top is at [tileTop], moves to its second row,
     * then has three rows join. Where [scrolls], the joined rows lie below its foot. Returns the
     * top of the first row as the menu opened.
     */
    private fun growMenu(tileTop: Float, rows: Int, scrolls: Boolean): Float {
        var items by mutableStateOf(openRows.take(rows).map { MenuItem(it, LoungeIcons.Pin) {} })
        rule.setContent {
            LoungeTheme {
                Box(Modifier.fillMaxSize()) {
                    Box(Modifier.offset(96.dp, tileTop.dp).size(384.dp, 216.dp).focusable())
                    TileMenuPopover(
                        tile = testTile("app:tv.a", "Alpha"),
                        anchor = Rect(96f, tileTop, 480f, tileTop + 216f),
                        items = items,
                        visibleState = MutableTransitionState(true),
                        onDismiss = {},
                    )
                }
            }
        }
        rule.waitForIdle()
        val firstTop = rule.onNode(isFocused()).fetchSemanticsNode().boundsInRoot.top
        press(Key.DirectionDown)
        rule.onNode(isFocused()).assert(hasText("Hide"))
        val before = rule.onNode(isFocused()).fetchSemanticsNode().boundsInRoot
        items = items + listOf(
            MenuItem(R.string.tile_menu_force_stop, LoungeIcons.Power) {},
            MenuItem(androidx.core.content.res.ResourcesCompat.ID_NULL, LoungeIcons.Play, words = "Resume") {},
            MenuItem(androidx.core.content.res.ResourcesCompat.ID_NULL, LoungeIcons.Play, words = "Search") {},
        )
        rule.waitForIdle()
        rule.onNode(isFocused()).assert(hasText("Hide"))
        assertEquals(before, rule.onNode(isFocused()).fetchSemanticsNode().boundsInRoot)
        // Down passes every row there was, then reaches the rows that joined, in the order they came,
        // each brought inside the screen's margins.
        repeat(rows - 2) { press(Key.DirectionDown) }
        val joined = listOf("Force stop", "Resume", "Search")
        for ((i, row) in joined.withIndex()) {
            press(Key.DirectionDown)
            rule.onNode(isFocused()).assert(hasText(row))
            val at = rule.onNode(isFocused()).fetchSemanticsNode().boundsInRoot
            assertTrue("$row at $at", at.top >= 54f && at.bottom <= 1080f - 54f)
            val more = rule.onAllNodesWithTag(MORE_BELOW_TAG).fetchSemanticsNodes()
            if (scrolls && i < joined.lastIndex) {
                // The row in focus ends on the menu's edge with the next wholly out of sight, and
                // the chevron under it still says there is more.
                rule.onNode(hasText(joined[i + 1])).assertIsNotDisplayed()
                assertEquals(1, more.size)
                assertTrue("the chevron sits under the rows", more[0].boundsInRoot.top >= at.bottom)
            } else {
                assertTrue("no chevron once nothing lies below", more.isEmpty())
            }
        }
        return firstTop
    }

    @Test
    @Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
    fun rowsThatJoinTheMenuLeaveTheRowInFocusWhereItWas() {
        val firstTop = growMenu(tileTop = 300f, rows = 2, scrolls = false)
        assertTrue("the menu opened beside its tile", firstTop >= 300f)
    }

    @Test
    @Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
    fun rowsThatJoinAMenuAlreadyHeldAboveTheBottomScrollIntoReach() {
        val firstTop = growMenu(tileTop = 820f, rows = openRows.size, scrolls = true)
        assertTrue("the menu opened lifted to stay on the screen", firstTop < 820f)
    }

    @Test
    fun allAppsHandsFocusToTheNeighbourOfAnAppThatLeaves() {
        var apps by mutableStateOf(listOf(testTile("app:a", "Alpha"), testTile("app:b", "Beta"), testTile("app:c", "Gamma")))
        var closed = 0
        rule.setContent {
            LoungeTheme {
                AllAppsScreen(
                    apps = apps,
                    sort = Prefs.SORT_AZ,
                    onSetSort = {},
                    visibleState = MutableTransitionState(true),
                    covered = false,
                    heldTileId = { null },
                    onTileClick = {},
                    onTileLongPress = { _, _, _ -> },
                    onClose = { closed++ },
                )
            }
        }
        rule.waitForIdle()
        rule.onNode(isFocused()).assert(hasContentDescription("Alpha", substring = true))
        press(Key.DirectionRight)
        rule.onNode(isFocused()).assert(hasContentDescription("Beta", substring = true))
        apps = apps.filter { it.id != "app:b" }
        rule.waitForIdle()
        rule.onNode(isFocused()).assert(hasContentDescription("Gamma", substring = true))
        press(Key.Back)
        rule.runOnIdle { assertEquals(1, closed) }
    }

    private fun appsNamed(vararg names: String): List<Tile> = names.map { testTile("app:$it", it) }

    private fun showAllApps(apps: List<Tile>) {
        rule.setContent {
            LoungeTheme {
                AllAppsScreen(
                    apps = apps,
                    sort = Prefs.SORT_AZ,
                    onSetSort = {},
                    visibleState = MutableTransitionState(true),
                    covered = false,
                    heldTileId = { null },
                    onTileClick = {},
                    onTileLongPress = { _, _, _ -> },
                    onClose = {},
                )
            }
        }
        rule.waitForIdle()
    }

    @Test
    fun aNameIsInOrderAndFiledUnderItsLetterInEitherAlphabet() {
        assertEquals(listOf('Y', 'E', '#', '#', '#'), listOf("YouTube", " équipe", "7plus", "日本", "").map { letterOf(it) })
        assertEquals(listOf('К', 'Я', 'Е', 'И'), listOf("Кинопоиск", "яндекс Музыка", "Ёлка", "Йога").map { letterOf(it) })
        val latin = nameOrder(Locale.ENGLISH)
        assertEquals(listOf("Alpha", "Équipe", "etch", "Zeta"), listOf("Zeta", "etch", "Équipe", "Alpha").sortedWith(latin))
        val russian = nameOrder(Locale.forLanguageTag("ru"))
        assertEquals(listOf("Еда", "Ёлка", "Жук", "Яндекс"), listOf("Яндекс", "Ёлка", "Жук", "Еда").sortedWith(russian))
        // Latin names alone have the whole alphabet, and a Cyrillic one leaves only the letters there are.
        assertEquals(listOf('#') + ('A'..'Z'), railOf(appsNamed("Zeta", "7plus", "日本"), latin))
        assertEquals(listOf('#', 'E', 'Y'), railOf(appsNamed("YouTube", "Équipe", "7plus", "Кинопоиск"), latin).filter { it <= 'Z' })
        assertEquals(listOf('Е', 'И', 'К', 'Я'), railOf(appsNamed("Яндекс", "YouTube", "Кинопоиск", "Йога", "Ива", "Ёлка"), russian).filter { it > 'Z' })
    }

    @Test
    fun chineseNamesShareTheAlphabetWithLatinOnesByPinyin() {
        val chinese = Locale.SIMPLIFIED_CHINESE
        val names = listOf("哔哩哔哩", "YouTube", "爱奇艺", "360影视", "微信", "Bilibili TV", "ＱＱ音乐", "腾讯视频", "Amazon")
        assertEquals(listOf('B', 'Y', 'A', '#', 'W', 'B', 'Q', 'T', 'A'), names.map { letterOf(it, byPinyin = true) })
        val sorted = names.sortedWith(nameOrder(chinese))
        assertEquals("#AABBQTWY".toList(), sorted.map { letterOf(it, byPinyin = true) })
        assertEquals(listOf('#') + ('A'..'Z'), railOf(appsNamed(*names.toTypedArray()), nameOrder(chinese), byPinyin = true))
        // Some words are read otherwise than character by character.
        assertEquals(listOf("qqyy", "cqyh", "wdjz", "ktykq", "kl"), listOf("QQ音乐", "重庆银行", "我的家长", "空调遥控器", "快乐").map(Pinyin::initials))
        assertEquals(listOf('C', 'Y', 'X', 'Z'), listOf("重庆卫视", "音乐", "厦门", "重点").map { letterOf(it, byPinyin = true) })
        // Every other language, and traditional Chinese, files a Chinese name under # as it is.
        assertEquals(listOf(true, true, true, false, false, false, false), listOf("zh", "zh-CN", "zh-Hans-SG", "zh-TW", "zh-Hant", "ja", "en").map { Pinyin.orders(Locale.forLanguageTag(it)) })
        assertEquals(listOf("Zeta", "日本"), listOf("日本", "Zeta").sortedWith(nameOrder(Locale.ENGLISH)))
    }

    @Test
    fun namesAreOrderedByTheKindOfChineseOnScreen() {
        for (set in listOf("zh", "zh-CN", "zh-SG", "zh-MY", "zh-US", "zh-AU", "zh-GB", "zh-Hans-HK", "zh-TW", "zh-HK", "zh-Hant")) {
            val resources = org.robolectric.RuntimeEnvironment.getApplication()
                .createConfigurationContext(android.content.res.Configuration().apply { setLocale(Locale.forLanguageTag(set)) }).resources
            // Which texts a bare zh-MY reads is Android's to say, and the order goes with them.
            val simplified = resources.getString(tv.lounge.design.R.string.language_tag) == "zh-CN"
            assertEquals(set, simplified, Pinyin.orders(namesLanguage(resources)))
        }
        val swedish = android.content.res.Configuration().apply { setLocale(Locale.forLanguageTag("sv")) }
        assertEquals("sv", namesLanguage(org.robolectric.RuntimeEnvironment.getApplication().createConfigurationContext(swedish).resources).language)
    }

    /** That they stand together is shown here; the strokes are the desktop's order, not the one Android has. */
    @Test
    fun namesInTraditionalChineseStandTogetherAheadOfTheAlphabet() {
        val names = listOf("YouTube", "愛奇藝", "Amazon", "三立新聞", "7-ELEVEN", "公視")
        for (tag in listOf("zh-TW", "zh-HK", "zh-Hant")) {
            val order = nameOrder(Locale.forLanguageTag(tag))
            val sorted = names.sortedWith(order)
            assertEquals("###" + "#AY", sorted.joinToString("") { letterOf(it).toString() })
            // By strokes, as the desktop's own tables have it.
            assertEquals(listOf("三立新聞", "公視", "愛奇藝"), sorted.filter { it.codePoints().anyMatch(::isHan) })
            assertEquals(listOf('#') + ('A'..'Z'), railOf(appsNamed(*names.toTypedArray()), order))
        }
    }

    @Test
    fun withoutTheReadingsNoLanguageGoesByPinyin() {
        var builds = 0
        val broken = PinyinInitials { builds++; error("no data") }
        assertEquals(listOf(false, false), listOf(Locale.SIMPLIFIED_CHINESE, Locale.ENGLISH).map(broken::orders))
        broken.warmUp()
        assertEquals(null, broken.initials("爱奇艺"))
        assertEquals(1, builds)
    }

    @Test
    fun aChineseAppIsFoundByAnyPartOfItsNameAndByItsInitials() {
        val apps = appsNamed("爱奇艺", "腾讯视频", "YouTube 儿童版", "Weixin")
        fun found(typed: String, byPinyin: Boolean = true) = arrange(apps, Prefs.SORT_AZ, typed, nameOrder(Locale.SIMPLIFIED_CHINESE), byPinyin).map { it.title }
        assertEquals(listOf("腾讯视频"), found("视频"))
        assertEquals(listOf("YouTube 儿童版"), found("youtube儿童"))
        assertEquals(listOf("YouTube 儿童版"), found("ＹｏｕＴｕｂｅ"))
        assertEquals(listOf("爱奇艺"), found("aqy"))
        assertEquals(listOf("腾讯视频"), found("TX"))
        assertEquals(listOf("QQ音乐"), arrange(appsNamed("QQ音乐", "QQ"), Prefs.SORT_AZ, "qqyy", nameOrder(Locale.SIMPLIFIED_CHINESE), byPinyin = true).map { it.title })
        assertEquals(emptyList<String>(), found("sp"))
        assertEquals(emptyList<String>(), found("aqy", byPinyin = false))
    }

    @Test
    @Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
    fun theAlphabetBesideAllAppsReachesCyrillicLetters() {
        showAllApps(appsNamed("Кинопоиск", "Кино", "Яндекс Музыка"))
        press(Key.DirectionLeft)
        rule.onNode(isFocused()).assert(hasContentDescription("Apps starting with К"))
        press(Key.DirectionDown)
        rule.onNode(isFocused()).assert(hasContentDescription("Apps starting with Я"))
        press(Key.DirectionRight)
        rule.onNode(isFocused()).assert(hasContentDescription("Яндекс Музыка", substring = true))
    }

    @Test
    @Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
    fun lettersOfTwoAlphabetsScrollWithTheGridAndStayOnTheScreen() {
        val apps = appsNamed(*(('A'..'Z') + ('А'..'Я').filter { it != 'Й' }).map { it.toString() }.toTypedArray())
        showAllApps(apps)
        // Each app has a letter of its own, so the last row of the grid starts at this one.
        val downs = (apps.size - 1) / 6
        val letter = "Apps starting with ${railOf(apps, nameOrder())[downs * 6]}"
        rule.onNodeWithContentDescription(letter).assertIsNotDisplayed()
        repeat(downs) { press(Key.DirectionDown) }
        rule.onNodeWithContentDescription(letter).assertIsDisplayed()
        press(Key.DirectionLeft)
        rule.onNode(isFocused()).assert(hasContentDescription(letter))
        repeat(downs * 6) {
            press(Key.DirectionUp)
            rule.onNode(isFocused()).assert(hasContentDescription("Apps starting with", substring = true)).assertIsDisplayed()
        }
    }

    @Test
    fun theGuideTakesFocusWhileItLoadsAndKeepsIt() {
        val ready = CountDownLatch(1)
        var dismissed = 0
        val start = System.currentTimeMillis()
        val guide = Guide(
            fromMs = start,
            toMs = start + 3 * 3_600_000,
            nowMs = start,
            channels = listOf(
                GuideChannel(
                    id = "chan:2",
                    name = "ABC",
                    number = "2",
                    logoPath = null,
                    lightArgb = 0xFFF2B263u,
                    action = "open:chan:2",
                    programmes = listOf(GuideProgramme(id = "p1", title = "News", subtitle = null, startMs = start, endMs = start + 1_800_000, isNow = true)),
                ),
            ),
        )
        rule.setContent {
            LoungeTheme {
                Box(Modifier.fillMaxSize()) {
                    Box(Modifier.offset(96.dp, 80.dp).size(200.dp, 56.dp).testTag("home").focusable())
                    GuideSheet(
                        loadGuide = { ready.await(10, TimeUnit.SECONDS); guide },
                        visibleState = MutableTransitionState(true),
                        onTune = {},
                        onDismiss = { dismissed++ },
                    )
                }
            }
        }
        rule.waitForIdle()
        // While the guide is read, its heading holds focus and the d-pad stays in the sheet.
        rule.onNode(isFocused()).assert(hasAnyDescendant(hasText("Reading the guide")))
        press(Key.DirectionUp)
        rule.onNode(isFocused()).assert(hasAnyDescendant(hasText("TV guide")))
        ready.countDown()
        rule.waitUntil(WITHIN_MS) { runCatching { rule.onNode(isFocused()).assert(hasContentDescription("News", substring = true)) }.isSuccess }
        rule.onNode(isFocused()).assert(hasContentDescription("ABC, News, On now", substring = true))
        press(Key.Back)
        rule.runOnIdle { assertEquals(1, dismissed) }
    }
}
