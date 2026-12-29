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

dependencies {
    api(project(":core-bindings"))
    api(libs.geckoview)
    implementation(libs.androidx.annotation)
    testImplementation(libs.junit)
    testImplementation(libs.json)
}
