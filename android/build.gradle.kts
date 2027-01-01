plugins {
    alias(libs.plugins.android.application) apply false
    alias(libs.plugins.android.library) apply false
    alias(libs.plugins.kotlin.compose) apply false
    alias(libs.plugins.ksp) apply false
    alias(libs.plugins.hilt) apply false
}

// Robolectric's copies of Android come through Gradle, so no test downloads one while it runs.
// One for each API level a test names. They change with Robolectric's version.
val robolectricAndroid = listOf("9-robolectric-4913185-2-i7", "14-robolectric-10818077-i7", "15-robolectric-13954326-i7").map { version ->
    // Each is resolved apart from the others, or the newest would stand in for all three.
    configurations.detachedConfiguration(dependencies.create("org.robolectric:android-all-instrumented:$version")).apply { isTransitive = false }
}

val robolectricFiles by tasks.registering(Sync::class) {
    from(robolectricAndroid)
    into(layout.buildDirectory.dir("robolectric"))
}

subprojects {
    tasks.withType<Test>().configureEach {
        dependsOn(robolectricFiles)
        systemProperty("robolectric.offline", "true")
        systemProperty("robolectric.dependency.dir", robolectricFiles.get().destinationDir.path)
        // The log says what a failed test expected and what it found.
        testLogging { exceptionFormat = org.gradle.api.tasks.testing.logging.TestExceptionFormat.FULL }
    }
}
