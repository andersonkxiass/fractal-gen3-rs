import org.jetbrains.compose.desktop.application.dsl.TargetFormat

plugins {
    alias(libs.plugins.kotlin.jvm)
    alias(libs.plugins.compose.multiplatform)
    alias(libs.plugins.compose.compiler)
}

dependencies {
    implementation(project(":shared"))
    implementation(compose.desktop.currentOs)
    implementation(compose.material3)
    implementation(libs.kotlinx.coroutines.swing)
    implementation(libs.jna)
    testImplementation(kotlin("test"))
}

tasks.test {
    // Opt-in inputs: a preset file for the screenshots, and FM3_LIVE=1 to run against a unit.
    listOf("FM3_SAMPLE_SYX", "FM3_LIVE", "FM3_LIVE_SLOT").forEach { k -> System.getenv(k)?.let { environment(k, it) } }
    outputs.upToDateWhen { false }
    testLogging { showStandardStreams = true }
}

// The Rust library for this machine, on the classpath where JNA looks for it
// (resource folder named after the platform, e.g. darwin-x86-64, darwin-aarch64).
val rustRoot = rootDir.parentFile
val nativeDir = layout.buildDirectory.dir("rustNative")

val hostNative by tasks.registering(Exec::class) {
    description = "Builds the Rust library for this machine and places it for JNA."
    workingDir = rustRoot
    val os = System.getProperty("os.name")
    val arch = if (System.getProperty("os.arch") in setOf("aarch64", "arm64")) "aarch64" else "x86-64"
    val (prefix, file) = when {
        os.startsWith("Mac") -> "darwin-$arch" to "libfractal_gen3_ffi.dylib"
        os.startsWith("Windows") -> "win32-$arch" to "fractal_gen3_ffi.dll"
        else -> "linux-$arch" to "libfractal_gen3_ffi.so"
    }
    val dest = nativeDir.get().dir(prefix).asFile
    commandLine(
        "sh", "-c",
        "cargo build --release -p fractal-gen3-ffi && mkdir -p ${dest.path} && cp target/release/$file ${dest.path}/",
    )
}

sourceSets["main"].resources.srcDir(nativeDir)
tasks.named("processResources") { dependsOn(hostNative) }

compose.desktop {
    application {
        mainClass = "io.github.andersonkxiass.fractalgen3.remote.MainKt"
        nativeDistributions {
            targetFormats(TargetFormat.Dmg)
            packageName = "FM3 Remote"
            packageVersion = "1.0.0"
        }
    }
}
