// The Rust core as an Android library: native code and generated Kotlin.
plugins { alias(libs.plugins.android.library) }

val abis = providers.gradleProperty("pb.abis").map { it.split(",").map(String::trim) }
val coreOut = layout.buildDirectory.dir("core")
val repo = rootProject.layout.projectDirectory.dir("../..")

android {
    namespace = "app.privatebrowser.core"
    compileSdk {
        version = release(libs.versions.compileSdk.get().toInt()) {
            minorApiLevel = libs.versions.compileSdkMinor.get().toInt()
        }
    }
    ndkVersion = libs.versions.ndk.get()
    defaultConfig { minSdk = libs.versions.minSdk.get().toInt() }
    sourceSets["main"].apply {
        kotlin.directories.add(coreOut.get().dir("kotlin").asFile.path)
        jniLibs.directories.add(coreOut.get().dir("jniLibs").asFile.path)
    }
}

val buildCore by tasks.registering(Exec::class) {
    description = "Builds the Rust core and its Kotlin bindings."
    inputs.files(
        fileTree(repo.dir("core")) {
            include("**/src/**", "**/Cargo.toml", "Cargo.lock", "rust-toolchain.toml")
            exclude("target/**")
        }
    ).withPathSensitivity(PathSensitivity.RELATIVE)
    inputs.file(repo.file("scripts/build-android-core.sh"))
    inputs.property("abis", abis)
    // Compiling the core is the slowest step, so its result is cached. All
    // that can change the result must be an input here; CI on main always
    // compiles it, whatever the cache holds.
    inputs.property("ndk", libs.versions.ndk)
    inputs.property("host", providers.systemProperty("os.name"))
    inputs.property("rustflags", providers.environmentVariable("RUSTFLAGS").orElse(""))
    outputs.dir(coreOut)
    outputs.cacheIf("every input is declared") { true }
    val sdk = androidComponents.sdkComponents
    environment(
        "ANDROID_NDK_HOME",
        sdk.sdkDirectory.get().dir("ndk/${libs.versions.ndk.get()}").asFile.path,
    )
    commandLine(
        listOf(repo.file("scripts/build-android-core.sh").asFile.path, coreOut.get().asFile.path) +
            abis.get()
    )
}

tasks.named("preBuild") { dependsOn(buildCore) }

dependencies {
    // UniFFI's Kotlin bindings call the core through JNA (ADR 0005).
    api(libs.jna) { artifact { type = "aar" } }
}
