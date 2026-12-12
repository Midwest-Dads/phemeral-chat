import java.net.URI
import org.gradle.api.artifacts.result.UnresolvedDependencyResult

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

val relayEndpointProperty = providers.gradleProperty("relayEndpoint")
val relayModeProperty = providers.gradleProperty("relayMode")
val relayEndpoint = relayEndpointProperty.orElse("").get()
val relayMode = relayModeProperty.orElse("test").get()
check(relayMode in setOf("test", "production")) { "relayMode must be test or production" }
if (relayEndpoint.isNotEmpty()) {
    val relayUri = URI(relayEndpoint)
    val relayHost = requireNotNull(relayUri.host) { "Explicit secure relay hostname required" }
    val canonicalOrigin = "wss://$relayHost" + if (relayUri.port == -1 || relayUri.port == 443) "" else ":${relayUri.port}"
    check(relayUri.scheme == "wss" && relayUri.rawUserInfo == null && relayUri.rawQuery == null && relayUri.rawFragment == null &&
        relayUri.rawPath == "/v0/ws" && relayEndpoint == "$canonicalOrigin/v0/ws" && relayEndpoint.length <= 255 &&
        relayHost.matches(Regex("[a-z0-9](?:[a-z0-9.-]*[a-z0-9])?")) && (relayUri.port == -1 || relayUri.port in 1..65535)) {
        "Relay endpoint must be canonical wss://host[:port]/v0/ws with no credentials/query/fragment"
    }
    if (relayMode == "test") check(!relayHost.endsWith(".phemeralchat.com") && relayHost != "phemeralchat.com") {
        "Production service is forbidden in development/tests"
    }
} else check(relayMode == "test") { "Production mode requires an explicit secure relay endpoint" }
// Release assembly always requires an explicit secure endpoint and environment, even for unsigned CI.
gradle.taskGraph.whenReady {
    if (relayMode == "production") check(allTasks.none { Regex("(?:compile|package|assemble|bundle|generate|process)Debug").containsMatchIn(it.name) }) {
        "Debug tasks cannot use production relay configuration"
    }
    if (allTasks.any { it.project.path == ":app" && (it.name.startsWith("packageRelease") || it.name == "bundleRelease") }) {
        check(relayEndpointProperty.isPresent && relayEndpoint.isNotEmpty() && relayModeProperty.isPresent) { "Release requires explicit relayEndpoint and relayMode" }
    }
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
        manifestPlaceholders["relayEndpoint"] = relayEndpoint
        manifestPlaceholders["relayMode"] = relayMode
        buildConfigField("String", "RELAY_ENDPOINT", "\"$relayEndpoint\"")
        buildConfigField("boolean", "TEST_RELAY", (relayMode == "test").toString())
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
        debug {
            // Development never acquires a production endpoint through a build-type override.
            buildConfigField("boolean", "TEST_RELAY", "true")
            manifestPlaceholders["relayMode"] = "test"
        }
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
    implementation("androidx.lifecycle:lifecycle-viewmodel-ktx:2.9.4")
    implementation("androidx.camera:camera-core:1.5.1")
    implementation("androidx.camera:camera-camera2:1.5.1")
    implementation("androidx.camera:camera-lifecycle:1.5.1")
    implementation("androidx.camera:camera-view:1.5.1")
    implementation("com.google.zxing:core:3.5.4")
    implementation("org.java-websocket:Java-WebSocket:1.6.0")
    // Never route library TRACE (which can include payloads/headers) to Android logging.
    implementation("org.slf4j:slf4j-nop:2.0.16")
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
    androidTestImplementation("androidx.test:runner:1.7.0")
}

kotlin { compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) } }

// TEMPORARY review-only resolver. Removed after Blacksmith-generated locks/hashes are audited.
if (providers.gradleProperty("reviewDependencies").orNull == "true") {
    tasks.register("resolveReviewDependencies") {
        doLast {
            val names = setOf("releaseCompileClasspath", "releaseRuntimeClasspath", "releaseUnitTestCompileClasspath",
                "releaseUnitTestRuntimeClasspath", "debugCompileClasspath", "debugRuntimeClasspath",
                "kotlinCompilerClasspath", "kotlinBuildToolsApiClasspath")
            configurations.filter { it.isCanBeResolved && it.name in names }.forEach { configuration ->
                // Resolve the graph, not ambiguous self-project Android test artifact variants.
                val failures = configuration.incoming.resolutionResult.allDependencies.filterIsInstance<UnresolvedDependencyResult>()
                check(failures.isEmpty()) { "Dependency resolution failed for ${configuration.name}" }
            }
        }
    }
}

dependencyLocking {
    lockAllConfigurations()
    lockMode.set(org.gradle.api.artifacts.dsl.LockMode.STRICT)
    // Kotlin's virtual/common metadata module can disappear during JVM variant substitution.
    // Keep the actual JVM stdlib locked; only ignore that metadata coordinate's presence.
    // Its artifact/metadata checksums are still verified if it is resolved.
    ignoredDependencies.add("org.jetbrains.kotlin:kotlin-stdlib-common")
}
