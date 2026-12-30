plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

val abis = providers.gradleProperty("pb.abis").get().split(",").map(String::trim)
val filterLists = layout.buildDirectory.dir("filter-assets")
val dangerousSites = layout.buildDirectory.dir("dangerous-assets")

android {
    namespace = "app.privatebrowser"
    compileSdk {
        version = release(libs.versions.compileSdk.get().toInt()) {
            minorApiLevel = libs.versions.compileSdkMinor.get().toInt()
        }
    }
    defaultConfig {
        applicationId = "app.privatebrowser"
        minSdk = libs.versions.minSdk.get().toInt()
        targetSdk = libs.versions.targetSdk.get().toInt()
        versionCode = providers.gradleProperty("pb.versionCode").get().toInt()
        versionName = "0.1.0"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        // Leaves the process without a working Gecko, so it gets one of its
        // own: see scripts/android-device-tests.sh.
        testInstrumentationRunnerArguments["notClass"] = "app.privatebrowser.TracesTest"
        ndk { abiFilters += abis }
    }
    signingConfigs {
        // The key and its passwords come from the environment, never the
        // repository (security rule 7).
        val store = System.getenv("PB_KEYSTORE")
        if (store != null) create("release") {
            storeFile = file(store)
            storePassword = System.getenv("PB_KEYSTORE_PASSWORD")
            keyAlias = System.getenv("PB_KEY_ALIAS")
            keyPassword = System.getenv("PB_KEYSTORE_PASSWORD")
        }
    }
    buildTypes {
        release {
            // Shrinking also removes GeckoView's log of page addresses
            // (security rule 2); see proguard-rules.pro.
            isMinifyEnabled = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro",
            )
            signingConfig = signingConfigs.findByName("release")
        }
    }
    buildFeatures {
        compose = true
        buildConfig = true
    }
    // Compressed libraries: a third of the download, for people who install
    // the APK directly.
    packaging { jniLibs { useLegacyPackaging = true } }
    sourceSets["main"].assets.directories.add(filterLists.get().asFile.path)
    sourceSets["main"].assets.directories.add(dangerousSites.get().asFile.path)
    androidResources { noCompress += "bin" } // hashes do not get smaller
}

val fetchFilterLists by tasks.registering(Exec::class) {
    description = "Downloads the pinned filter lists that ship in the app."
    val script = rootProject.file("../../scripts/fetch-filter-lists.sh")
    inputs.files(script, rootProject.file("../../tools/lists/prepare.py"))
    outputs.dir(filterLists)
    commandLine(script.path, filterLists.get().dir("filters").asFile.path)
}

val fetchDangerousSites by tasks.registering(Exec::class) {
    description = "Downloads the pinned list of dangerous sites that ships in the app."
    val script = rootProject.file("../../scripts/fetch-dangerous-sites.sh")
    inputs.files(
        script,
        rootProject.file("../../tools/lists/dangerous.py"),
        rootProject.file("../../tools/lists/dangerous-sites.pin"),
    )
    outputs.dir(dangerousSites)
    commandLine(script.path, dangerousSites.get().file("dangerous-sites.bin").asFile.path)
}

tasks.named("preBuild") { dependsOn(fetchFilterLists, fetchDangerousSites) }

dependencies {
    implementation(project(":adapters"))
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.material3)
    implementation(libs.compose.icons)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.core)
    implementation(libs.coroutines.android)
    testImplementation(libs.junit)
    androidTestImplementation(platform(libs.compose.bom))
    androidTestImplementation(libs.compose.ui.test)
    androidTestImplementation(libs.compose.ui.test.accessibility)
    androidTestImplementation(libs.androidx.test.runner)
    androidTestImplementation(libs.androidx.test.junit)
    debugImplementation(libs.compose.ui.test.manifest)
}
