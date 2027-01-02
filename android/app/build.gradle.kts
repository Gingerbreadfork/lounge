plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.ksp)
    alias(libs.plugins.hilt)
}

// A real release key comes from ~/.gradle/gradle.properties (lounge.storeFile, storePassword,
// keyAlias, keyPassword); without one, release builds sign with the debug key.
val releaseStore = providers.gradleProperty("lounge.storeFile").orNull?.takeIf { it.isNotBlank() }

android {
    namespace = "tv.lounge.launcher"
    compileSdk = 37

    defaultConfig {
        applicationId = "tv.lounge.launcher"
        minSdk = 28
        targetSdk = 37
        versionCode = 46
        versionName = "1.2.8"
        ndk { abiFilters += listOf("arm64-v8a", "armeabi-v7a") }
    }

    signingConfigs {
        if (releaseStore != null) {
            create("release") {
                storeFile = file(releaseStore)
                storePassword = providers.gradleProperty("lounge.storePassword").orNull
                keyAlias = providers.gradleProperty("lounge.keyAlias").orNull
                keyPassword = providers.gradleProperty("lounge.keyPassword").orNull
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")
        }
        debug {
            applicationIdSuffix = ".debug"
        }
        // Release without R8, for capturing the baseline profile (tools/baseline-profile.sh).
        create("profile") {
            initWith(getByName("release"))
            isMinifyEnabled = false
            isShrinkResources = false
            applicationIdSuffix = ".profile"
            matchingFallbacks += listOf("release")
            signingConfig = signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")
        }
    }

    buildFeatures { compose = true }
    // The languages Lounge is written in; libraries' text in any other is left out.
    androidResources { localeFilters += listOf("en", "cs", "de", "es", "fil", "fr", "hu", "in", "it", "nl", "pl", "pt", "pt-rPT", "ro", "ru", "tr", "zh-rCN", "zh-rTW") }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    packaging {
        jniLibs { useLegacyPackaging = false }
        resources.excludes += setOf("META-INF/AL2.0", "META-INF/LGPL2.1")
    }
}

// A release signed with the debug key installs, but no release signed with the real key can update it.
if (releaseStore == null) {
    tasks.named { it == "packageRelease" || it == "packageProfile" }.configureEach {
        doFirst {
            logger.warn("Warning: $name signs with the debug key because lounge.storeFile is not set. No real release can update this APK.")
        }
    }
}

composeCompiler {
    stabilityConfigurationFiles.add(rootProject.layout.projectDirectory.file("compose-stability.conf"))
}

dependencies {
    implementation(project(":core:bindings"))
    implementation(project(":core:design"))
    implementation(project(":core:platform"))
    implementation(project(":collector:apps"))
    implementation(project(":collector:tvprovider"))
    implementation(project(":collector:media"))
    implementation(project(":collector:inputs"))
    implementation(project(":feature:home"))
    implementation(project(":power"))
    implementation(project(":update"))

    val bom = platform(libs.compose.bom)
    implementation(bom)
    implementation(libs.compose.ui)
    implementation(libs.compose.foundation)
    implementation(libs.compose.runtime)
    implementation(libs.tv.material)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.androidx.lifecycle.runtime.ktx)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    implementation(libs.androidx.lifecycle.process)
    implementation(libs.androidx.core.ktx)
    implementation(libs.kotlinx.coroutines.android)
    implementation(libs.coil.compose)
    implementation(libs.coil.svg)
    implementation(libs.hilt.android)
    implementation(libs.androidx.profileinstaller)
    implementation(libs.androidx.savedstate)
    // Composition tracing in Perfetto, only in the profile build (names every composable in the trace).
    "profileImplementation"(libs.compose.runtime.tracing)
    "profileImplementation"("androidx.tracing:tracing-perfetto-binary:1.0.0")
    ksp(libs.hilt.compiler)
    debugImplementation(libs.compose.ui.tooling)
}

// Fails an assemble whose APK holds a function with more registers than a device will verify.
listOf("debug", "release", "profile").forEach { variant ->
    val check = tasks.register<Exec>("check${variant.replaceFirstChar { it.uppercase() }}DexRegisters") {
        val apk = layout.buildDirectory.file("outputs/apk/$variant/app-$variant.apk")
        commandLine("python3", rootProject.file("../tools/dex_registers.py").path, apk.get().asFile.path)
    }
    tasks.matching { it.name == "assemble${variant.replaceFirstChar { it.uppercase() }}" }.configureEach { finalizedBy(check) }
}

// Fails a release whose core library makes a system call that an older Android would end the app for.
val checkNativeSyscalls = tasks.register<Exec>("checkReleaseNativeSyscalls") {
    val apk = layout.buildDirectory.file("outputs/apk/release/app-release.apk")
    commandLine("python3", rootProject.file("../tools/native_syscalls.py").path, apk.get().asFile.path)
}
tasks.matching { it.name == "assembleRelease" }.configureEach { finalizedBy(checkNativeSyscalls) }
