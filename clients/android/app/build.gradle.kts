plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

val keyPath = providers.environmentVariable("PHEMERAL_ANDROID_KEYSTORE_PATH").orNull
val releasePassword = providers.environmentVariable("PHEMERAL_ANDROID_STORE_PASSWORD").orNull
check((keyPath == null) == (releasePassword == null)) { "Incomplete release signing configuration" }

android {
    namespace = "chat.phemeral.android"
    compileSdk = 36
    buildToolsVersion = "35.0.0"
    ndkVersion = "28.2.13676358"
    defaultConfig {
        applicationId = "chat.phemeral.android"
        minSdk = 28
        targetSdk = 36
        versionCode = providers.gradleProperty("releaseVersionCode").orElse("1").get().toInt()
        versionName = providers.gradleProperty("releaseVersion").orElse("0.0.1").get()
        ndk { abiFilters += "arm64-v8a" }
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }
    signingConfigs {
        if (keyPath != null) {
            create("persistentRelease") {
                storeFile = file(keyPath)
                storePassword = releasePassword
                keyAlias = "phemeral"
                keyPassword = releasePassword
                storeType = "JKS"
            }
        }
    }
    buildTypes {
        release {
            isDebuggable = false
            isMinifyEnabled = false
            if (keyPath != null) signingConfig = signingConfigs.getByName("persistentRelease")
        }
    }
    buildFeatures { compose = true; buildConfig = true }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    sourceSets["main"].java.srcDir(layout.buildDirectory.dir("generated/uniffi"))
    sourceSets["main"].jniLibs.srcDir(layout.buildDirectory.dir("generated/jniLibs"))
    packaging { jniLibs { useLegacyPackaging = false } }
    lint {
        abortOnError = true
        warningsAsErrors = true
        // Deliberately frozen first-phone toolchain/API; upgrade separately, not on each CI run.
        // ChromeOS/x86 is not supported by this arm64-only phone prototype.
        disable += setOf("OldTargetApi", "AndroidGradlePluginVersion", "GradleDependency",
            "NewerVersionAvailable", "ChromeOsAbiSupport")
    }
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2025.11.01"))
    implementation("androidx.activity:activity-compose:1.11.0")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.ui:ui")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.10.2")
    implementation("net.java.dev.jna:jna:5.17.0@aar")
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
    androidTestImplementation("androidx.test:runner:1.7.0")
}

kotlin { compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) } }

dependencyLocking {
    lockAllConfigurations()
    // Kotlin's virtual/common metadata module can disappear during JVM variant substitution.
    // Keep the actual JVM stdlib locked; only ignore that metadata coordinate's presence.
    // Its artifact/metadata checksums are still verified if it is resolved.
    ignoredDependencies.add("org.jetbrains.kotlin:kotlin-stdlib-common")
}
