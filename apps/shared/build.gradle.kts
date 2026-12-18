plugins {
    alias(libs.plugins.kotlin.multiplatform)
    alias(libs.plugins.android.kmp.library)
    alias(libs.plugins.compose.multiplatform)
    alias(libs.plugins.compose.compiler)
}

// ── Kotlin bindings for the Rust library ───────────────────────────────

val rustRoot = rootDir.parentFile
val hostLibrary = rustRoot.resolve(
    "target/release/libfractal_gen3_ffi." + if (System.getProperty("os.name").startsWith("Mac")) "dylib" else "so",
)

val uniffiBindings by tasks.registering(Exec::class) {
    description = "Generates the Kotlin bindings from the host build of the Rust library."
    workingDir = rustRoot
    val outDir = layout.buildDirectory.dir("generated/uniffi")
    outputs.dir(outDir)
    outputs.upToDateWhen { false } // cargo decides what to rebuild
    val out = outDir.get().asFile.path
    commandLine(
        "sh", "-c",
        "cargo build --release -p fractal-gen3-ffi && cargo run --release -p uniffi-bindgen -- generate " +
            "--library ${hostLibrary.path} --language kotlin --no-format --out-dir $out",
    )
}



// Both targets run on a JVM, so the generated bindings (Kotlin over JNA) live in commonMain.
kotlin {
    androidLibrary {
        namespace = "io.github.andersonkxiass.fractalgen3.remote.shared"
        compileSdk = 37
        minSdk = 26
    }
    jvm("desktop")

    sourceSets {
        commonMain {
            kotlin.srcDir(uniffiBindings)
            dependencies {
                implementation(compose.runtime)
                implementation(compose.foundation)
                implementation(compose.material3)
                implementation(compose.ui)
                implementation(libs.kotlinx.coroutines.core)
                // Android needs JNA's .aar (with its native part); the app adds it.
                compileOnly(libs.jna)
            }
        }
        androidMain.dependencies {
            implementation(libs.androidx.activity.compose)
        }
        named("desktopMain").dependencies {
            implementation(libs.jna)
        }
    }
}

