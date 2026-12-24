import java.util.Properties
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("rust")
}

// Версия одна на весь проект и берётся из корневого Cargo.toml (AGENTS.md §9).
// Tauri при таком источнике оставляет versionCode равным 1, и обновление APK
// не ставится: https://github.com/tauri-apps/tauri/issues/13201
val appVersion = Regex("""(?m)^version = "([^"]+)"""")
    .find(rootProject.file("../../../../Cargo.toml").readText())!!.groupValues[1]

// 0.9.0-beta.2 -> 900002, 0.9.0 -> 900099: выпуск всегда новее своих пробных сборок.
val appVersionCode = Regex("""^(\d+)\.(\d+)\.(\d+)(?:-[a-z]+\.(\d+))?$""").find(appVersion)!!.let { match ->
    val (major, minor, patch, preview) = match.destructured
    (major.toInt() * 1_000_000 + minor.toInt() * 1_000 + patch.toInt()) * 100 +
        (if (preview.isEmpty()) 99 else preview.toInt().coerceIn(1, 98))
}

// Ключ подписи: локально keystore.properties, в CI — переменные окружения.
val signing = Properties().apply {
    val file = rootProject.file("keystore.properties")
    if (file.exists()) file.inputStream().use { load(it) }
}
fun signingValue(name: String, env: String): String? =
    signing.getProperty(name) ?: System.getenv(env)?.takeIf { it.isNotEmpty() }

android {
    compileSdk = 36
    namespace = "dev.printpilot.mobile"
    defaultConfig {
        manifestPlaceholders["usesCleartextTraffic"] = "false"
        applicationId = "dev.printpilot.mobile"
        minSdk = 31
        targetSdk = 36
        versionCode = appVersionCode
        versionName = appVersion
    }
    signingConfigs {
        create("release") {
            signingValue("storeFile", "ANDROID_KEYSTORE")?.let {
                storeFile = file(it)
                storePassword = signingValue("password", "ANDROID_KEYSTORE_PASSWORD")
                keyAlias = signingValue("keyAlias", "ANDROID_KEY_ALIAS")
                keyPassword = signingValue("password", "ANDROID_KEYSTORE_PASSWORD")
            }
        }
    }
    buildTypes {
        getByName("debug") {
            manifestPlaceholders["usesCleartextTraffic"] = "true"
            isDebuggable = true
            isJniDebuggable = true
            isMinifyEnabled = false
            packaging {
                jniLibs.keepDebugSymbols.add("*/arm64-v8a/*.so")
                jniLibs.keepDebugSymbols.add("*/armeabi-v7a/*.so")
                jniLibs.keepDebugSymbols.add("*/x86/*.so")
                jniLibs.keepDebugSymbols.add("*/x86_64/*.so")
            }
        }
        getByName("release") {
            signingConfig = signingConfigs.getByName("release").takeIf { it.storeFile != null }
            optimization {
               enable = true
            }
            proguardFiles(
                *fileTree(".") {
                  include("**/*.pro")
                  exclude("build/**")
                }.files.toTypedArray()
            )
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }
    buildFeatures {
        buildConfig = true
    }
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_1_8
    }
}

rust {
    rootDirRel = "../../../"
}

dependencies {
    implementation("androidx.webkit:webkit:1.14.0")
    implementation("androidx.appcompat:appcompat:1.7.1")
    implementation("androidx.activity:activity-ktx:1.10.1")
    implementation("com.google.android.material:material:1.12.0")
    implementation("androidx.lifecycle:lifecycle-process:2.10.0")
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test.ext:junit:1.1.4")
    androidTestImplementation("androidx.test.espresso:espresso-core:3.5.0")
}

apply(from = file("tauri.build.gradle.kts"))
