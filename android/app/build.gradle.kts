plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.kotlin.serialization)
    alias(libs.plugins.ksp)
}

// The app is released with the server and numbered by the same date, so each
// release is an upgrade to Android and the server can tell what's newer. A
// nightly (2026.11.5-nightly) comes just before that day's stable release; the
// server works the number out the same way (version_code in go_app.rs). A test
// build made on a developer's computer (2026.11.5-localbuild) numbers as that
// day's nightly.
val djinnVersion: String = providers.gradleProperty("djinnVersion").orNull
    ?: Regex("(?m)^version = \"([0-9.]+(?:-nightly|-localbuild)?)\"").find(rootDir.resolve("../Cargo.toml").readText())!!.groupValues[1]
val nightly = djinnVersion.endsWith("-nightly") || djinnVersion.endsWith("-localbuild")
val release: List<Int> = djinnVersion.removeSuffix("-nightly").removeSuffix("-localbuild").split('.').map(String::toInt)

// The translations are the web app's (web/src/i18n), shared, copied into the
// app's assets as i18n/<lang>.json.
val copyTranslations by tasks.registering(Sync::class) {
    from("../../web/src/i18n") { include("*.json") }
    into(layout.buildDirectory.dir("generated/translations/i18n"))
}
tasks.named("preBuild") { dependsOn(copyTranslations) }

// MilkDrop for the visuals: the web app's MilkDrop frame (web/dist/milkdrop.html
// and the scripts it loads, so `npm run build` in web/ comes first) and DJINN's
// own presets, copied into the app's assets under milkdrop/. Built without the
// web app, the app offers no MilkDrop.
val webDist: File = rootDir.resolve("../web/dist")
fun milkdropScripts(): List<File> {
    val page = webDist.resolve("milkdrop.html")
    if (!page.isFile) return emptyList()
    val found = linkedSetOf<File>()
    val todo = ArrayDeque(
        Regex("/assets/[A-Za-z0-9_.-]+\\.js").findAll(page.readText()).map { webDist.resolve(it.value.removePrefix("/")) }.toList(),
    )
    while (todo.isNotEmpty()) {
        val file = todo.removeFirst()
        if (!file.isFile || !found.add(file)) continue
        Regex("\"\\./([A-Za-z0-9_.-]+\\.js)\"").findAll(file.readText()).forEach { todo.add(file.parentFile.resolve(it.groupValues[1])) }
    }
    return found.toList()
}
val copyMilkdrop by tasks.registering(Sync::class) {
    into(layout.buildDirectory.dir("generated/milkdrop/milkdrop"))
    from(provider { listOf(webDist.resolve("milkdrop.html")).filter(File::isFile) })
    from(provider { milkdropScripts() }) { into("assets") }
    from("../../web/src/milkdrop/presets") {
        include("*.milk")
        into("own")
    }
}
tasks.named("preBuild") { dependsOn(copyMilkdrop) }

android {
    sourceSets.getByName("main").assets.srcDir(file("build/generated/translations"))
    sourceSets.getByName("main").assets.srcDir(file("build/generated/milkdrop"))
    namespace = "com.newterrastudios.djinn.go"
    compileSdk = 37

    defaultConfig {
        applicationId = "com.newterrastudios.djinn.go"
        // The lowest the libraries allow: Cast and WorkManager need 24.
        minSdk = 24
        targetSdk = 37
        versionCode = (release[0] * 10_000 + release[1] * 100 + release[2]) * 100 + if (nightly) 0 else 50
        versionName = "%04d.%02d.%02d".format(release[0], release[1], release[2]) + if (nightly) "-nightly" else ""
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    // The release key comes from the release workflow; see docs/releasing.md.
    val keystore = System.getenv("DJINN_ANDROID_KEYSTORE")
    if (keystore != null) {
        signingConfigs.create("release") {
            storeFile = file(keystore)
            storePassword = System.getenv("DJINN_ANDROID_KEYSTORE_PASSWORD")
            keyAlias = System.getenv("DJINN_ANDROID_KEY_ALIAS")
            keyPassword = System.getenv("DJINN_ANDROID_KEY_PASSWORD")
        }
    }

    buildTypes {
        debug {
            applicationIdSuffix = ".debug"
        }
        release {
            if (keystore != null) signingConfig = signingConfigs.getByName("release")
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }

    buildFeatures {
        buildConfig = true
        compose = true
    }

    // The Android plugin's Compose Preview task needs the app's resources
    // in unit tests; without them, listing every task (as an editor's Gradle
    // panel does) fails to configure.
    testOptions {
        unitTests.isIncludeAndroidResources = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

// The same task also wants unit tests set up for release builds (they're
// only made, never run unless asked for).
androidComponents {
    beforeVariants(selector().withBuildType("release")) {
        it.hostTests[com.android.build.api.variant.HostTestBuilder.UNIT_TEST_TYPE]?.enable = true
    }
}

dependencies {
    implementation(libs.androidx.core)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.material3)
    implementation(libs.compose.icons)
    implementation(libs.media3.exoplayer)
    implementation(libs.media3.session)
    implementation(libs.media3.okhttp)
    implementation(libs.media3.inspector)
    implementation(libs.okhttp)
    implementation(libs.serialization.json)
    implementation(libs.coil.compose)
    implementation(libs.coil.okhttp)
    implementation(libs.coroutines.guava)
    implementation(libs.room.runtime)
    implementation(libs.room.ktx)
    ksp(libs.room.compiler)
    implementation(libs.work)
    implementation(libs.camerax.camera2)
    implementation(libs.camerax.lifecycle)
    implementation(libs.camerax.view)
    implementation(libs.zxing)
    implementation(libs.mediarouter)
    implementation(libs.cast)
    // Cast brings an old one, which lint rejects with the activity result APIs.
    implementation(libs.fragment)
    testImplementation(libs.junit)
    androidTestImplementation(libs.androidx.test.runner)
    androidTestImplementation(libs.androidx.test.junit)
}
