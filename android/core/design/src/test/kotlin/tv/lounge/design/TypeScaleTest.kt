package tv.lounge.design

import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Test

class TypeScaleTest {
    @Test
    fun largerTextGrowsEveryStyleByTheWholeFactor() {
        val base = LoungeTypography.Default
        assertSame(base, base.scaled(1f))
        val large = base.scaled(1.3f)
        val pairs = listOf(
            base.displayXl to large.displayXl, base.displayL to large.displayL, base.headline to large.headline, base.clock to large.clock,
            base.title to large.title, base.body to large.body, base.meta to large.meta, base.caption to large.caption,
        )
        for ((was, now) in pairs) {
            assertEquals(was.fontSize.value * 1.3f, now.fontSize.value, 0.001f)
            assertEquals(was.lineHeight.value * 1.3f, now.lineHeight.value, 0.001f)
            assertEquals(was.letterSpacing, now.letterSpacing)
        }
    }
}
