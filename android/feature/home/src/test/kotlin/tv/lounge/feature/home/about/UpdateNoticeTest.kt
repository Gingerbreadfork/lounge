package tv.lounge.feature.home.about

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import tv.lounge.core.UpdateNotice
import tv.lounge.update.InstallPath
import tv.lounge.update.Next
import tv.lounge.update.Release
import tv.lounge.update.UpdateMode
import tv.lounge.update.UpdateState
import tv.lounge.update.Version

/** What the home says of a new version. */
class UpdateNoticeTest {
    private val release = Release(Version.parse("9.0.0")!!, "v9.0.0", "lounge.apk", "http://x", 10, "", null, "", "")
    private val available = UpdateState.Available(release)
    private fun ready(path: InstallPath) = UpdateState.Ready(release, File("x"), "", path)

    @Test
    fun aVersionThatInstallsByItselfIsNotAnnouncedBeforehand() {
        assertNull(updateNotice(available, UpdateMode.Install, null))
        assertNull(updateNotice(ready(InstallPath.Silent), UpdateMode.Install, null))
        // One that needs the person does ask.
        assertEquals(UpdateNotice.Ready("9.0.0"), updateNotice(ready(InstallPath.NeedsPermission), UpdateMode.Install, null))
    }

    @Test
    fun aPersonWhoAsksToBeToldHearsOfItAtEachStep() {
        assertEquals(UpdateNotice.Available("9.0.0"), updateNotice(available, UpdateMode.Tell, null))
        assertEquals(UpdateNotice.Ready("9.0.0"), updateNotice(ready(InstallPath.Silent), UpdateMode.Tell, null))
        assertNull(updateNotice(available, UpdateMode.Off, null))
        // A download that failed waits to be asked for again. One that Lounge has given up on does not.
        fun failed(next: Next) = UpdateState.Failed("Cause.", next, release, 1L, "Cause.")
        assertEquals(UpdateNotice.Available("9.0.0"), updateNotice(failed(Next.WhenAsked), UpdateMode.Tell, null))
        assertNull(updateNotice(failed(Next.NextRelease), UpdateMode.Tell, null))
    }

    @Test
    fun notesThatWereNotOpenedAreOfferedUntilThereIsSomethingNewer() {
        assertEquals(UpdateNotice.Installed("1.2.0"), updateNotice(UpdateState.UpToDate(1L), UpdateMode.Install, "1.2.0"))
        assertEquals(UpdateNotice.Available("9.0.0"), updateNotice(available, UpdateMode.Tell, "1.2.0"))
        assertNull(updateNotice(UpdateState.UpToDate(1L), UpdateMode.Install, null))
    }
}
