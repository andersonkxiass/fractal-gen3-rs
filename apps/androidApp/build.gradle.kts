import java.io.File

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.compose.compiler)
}

android {
    namespace = "io.github.andersonkxiass.fractalgen3.remote"
    compileSdk = 37

    defaultConfig {
        applicationId = "io.github.andersonkxiass.fractalgen3.remote"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
        // The ABIs the Rust library is built for (see cargoNdk below).
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
    }

    buildFeatures { compose = true }

    sourceSets["main"].jniLibs.directories.add(layout.buildDirectory.dir("rustJniLibs").get().asFile.path)
}

dependencies {
    implementation(project(":shared"))
    implementation(libs.androidx.activity.compose)
    implementation(libs.kotlinx.coroutines.android)
    implementation("${libs.jna.get()}@aar")
}

val rustRoot = rootDir.parentFile
val sdkDir = File(System.getenv("ANDROID_HOME") ?: "${System.getProperty("user.home")}/Library/Android/sdk")
val ndkDir = File(sdkDir, "ndk").listFiles()?.filter { it.isDirectory }?.maxByOrNull { it.name }

val cargoNdk by tasks.registering(Exec::class) {
    description = "Builds the Rust library for the device ABIs."
    workingDir = rustRoot
    ndkDir?.let { environment("ANDROID_NDK_HOME", it.path) }
    commandLine(
        "cargo", "ndk", "-t", "arm64-v8a", "-t", "x86_64",
        "-o", layout.buildDirectory.dir("rustJniLibs").get().asFile.path,
        "build", "--release", "-p", "fractal-gen3-ffi",
    )
}

tasks.named("preBuild") { dependsOn(cargoNdk) }
