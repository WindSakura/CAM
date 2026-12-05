import org.jetbrains.kotlin.gradle.ExperimentalWasmDsl

plugins {
    kotlin("multiplatform") version "2.4.21"
    kotlin("plugin.serialization") version "2.4.21"
    id("org.jetbrains.kotlin.plugin.compose") version "2.4.21"
    id("org.jetbrains.compose") version "1.12.2"
}

group = "cam.tauri"
version = "4.0.0"

kotlin {
    @OptIn(ExperimentalWasmDsl::class)
    wasmJs {
        outputModuleName.set("camApp")
        browser {
            commonWebpackConfig {
                outputFileName = "camApp.js"
            }
        }
        binaries.executable()
    }

    sourceSets {
        commonMain.dependencies {
            implementation(compose.runtime)
            implementation(compose.foundation)
            implementation(compose.ui)
            implementation(compose.components.resources)
            implementation("org.jetbrains.kotlinx:kotlinx-coroutines-core:1.10.2")
            implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.8.1")
            implementation("io.github.suqi8.coui.kmp:coui-ui:2.1.0")
            implementation("io.github.suqi8.coui.kmp:coui-preference:2.1.0")
            implementation("io.github.suqi8.coui.kmp:coui-blur:2.1.0")
        }
    }
}

compose.resources {
    packageOfResClass = "cam.resources"
}
