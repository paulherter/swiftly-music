package de.paulherter.swiftly.music

import android.app.Application
import android.content.Intent
import android.content.pm.PackageManager
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

/** The icon on the home screen that belongs to the look. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class)
class AppIconsTest {
    private val app get() = RuntimeEnvironment.getApplication()

    /** What the launcher would show. */
    private fun shown(): List<String> = app.packageManager.queryIntentActivities(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER).setPackage(app.packageName), 0).map { it.activityInfo.name.substringAfterLast('.') }

    @Test fun everyIconHasItsAliasInTheManifest() {
        val all = app.packageManager.getPackageInfo(app.packageName, PackageManager.GET_ACTIVITIES or PackageManager.MATCH_DISABLED_COMPONENTS).activities.orEmpty().map { it.name }.filter { ".icon." in it }
        assertEquals(AppIcons.all.map { AppIcons.component(app, it).className }.sorted(), all.sorted())
    }

    @Test fun theNamesOfTheCoreLeadToTheirIcon() {
        assertEquals("Standard", AppIcons.of(null).name)
        assertEquals("LookNeonNight", AppIcons.of("AppIcon-NeonNight").name)
        assertEquals("LookGold", AppIcons.of("AppIcon-LookGold").name)
        assertEquals("Standard", AppIcons.of("AppIcon-Unknown").name)
    }

    @Test fun alwaysExactlyOneIconIsShown() {
        assertEquals(listOf("Standard"), shown())
        AppIcons.wear(app, "AppIcon-Winter")
        assertEquals(listOf("LookWinter"), shown())
        AppIcons.wear(app, "AppIcon-LookGold")
        assertEquals(listOf("LookGold"), shown())
        AppIcons.wear(app, null)
        assertEquals(listOf("Standard"), shown())
    }
}
