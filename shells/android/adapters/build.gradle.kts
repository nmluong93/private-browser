plugins { alias(libs.plugins.android.library) }

android {
    namespace = "app.privatebrowser.adapters"
    compileSdk {
        version = release(libs.versions.compileSdk.get().toInt()) {
            minorApiLevel = libs.versions.compileSdkMinor.get().toInt()
        }
    }
    defaultConfig {
        minSdk = libs.versions.minSdk.get().toInt()
    }
}

// Gecko installs a built-in extension again only when its version changes,
// so it carries the app's.
val shieldsExtension by tasks.registering(Sync::class) {
    description = "Copies the extension with the app's version."
    val version = providers.gradleProperty("pb.versionCode").get()
    inputs.property("version", version)
    from("src/main/shields")
    into(layout.buildDirectory.dir("extension/shields"))
    filesMatching("manifest.json") { filter { it.replace("@VERSION@", "1.$version") } }
}
android.sourceSets["main"].assets.directories
    .add(layout.buildDirectory.dir("extension").get().asFile.path)
tasks.named("preBuild") { dependsOn(shieldsExtension) }

dependencies {
    api(project(":core-bindings"))
    api(libs.geckoview)
    implementation(libs.androidx.annotation)
    implementation(libs.coroutines.android)
    constraints {
        implementation(libs.guava) {
            because("GeckoView brings an older one with CVE-2026-102554")
        }
    }
    testImplementation(libs.junit)
    testImplementation(libs.json)
}
