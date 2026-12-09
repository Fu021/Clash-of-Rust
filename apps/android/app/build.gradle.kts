plugins { id("com.android.application") }

val appVersion = providers.gradleProperty("appVersion").orElse("0.7.6-dev.1.client-interactions").get()
val appVersionCode = providers.gradleProperty("appVersionCode").orElse("605000").get().toInt()
val selectedAbi = providers.gradleProperty("appAbi").orNull
val selectedNdkVersion = providers.gradleProperty("appNdkVersion").orNull

android {
    namespace = "org.clashofrust.android"
    selectedNdkVersion?.let { ndkVersion = it }
    compileSdk {
        version = release(37) {
            minorApiLevel = 2
        }
    }
    buildToolsVersion = "37.0.0"
    testBuildType = "release"
    defaultConfig {
        applicationId = "org.clashofrust.android"
        minSdk = 26
        targetSdk = 36
        versionName = appVersion
        versionCode = appVersionCode
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk { abiFilters += selectedAbi?.let { listOf(it) } ?: listOf("arm64-v8a", "armeabi-v7a", "x86_64") }
    }
    signingConfigs {
        val signingFile = System.getenv("ANDROID_KEYSTORE_PATH")
        if (signingFile != null) {
            create("distribution") {
                storeType = "PKCS12"
                storeFile = file(signingFile)
                storePassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("ANDROID_KEY_ALIAS")
                keyPassword = System.getenv("ANDROID_KEY_PASSWORD")
            }
        }
    }
    buildTypes {
        debug { isJniDebuggable = false }
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.findByName("distribution")
                ?: if (System.getenv("ANDROID_CI_TEST") == "1") signingConfigs.getByName("debug") else null
            vcsInfo { include = false }
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    packaging {
        // NDK r28 and the Rust linker produce 16 KiB aligned ELF libraries.
        jniLibs.useLegacyPackaging = true
        resources.excludes += setOf("META-INF/DEPENDENCIES", "META-INF/INDEX.LIST")
    }
    sourceSets["main"].jniLibs.directories.add(layout.projectDirectory.dir("native-libs").asFile.path)
    sourceSets["main"].assets.directories.add(layout.projectDirectory.dir("offline-assets").asFile.path)
    sourceSets["main"].res.directories.add(layout.projectDirectory.dir("generated-res").asFile.path)
    sourceSets["androidTest"].assets.directories.add(layout.projectDirectory.dir("../../../resources/appearance/examples").asFile.path)
    lint { abortOnError = true }
}
dependencies {
    implementation(files("libs/mihomo.aar"))
    androidTestImplementation("androidx.test:runner:1.7.0")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
}
tasks.withType<JavaCompile>().configureEach {
    options.compilerArgs.add("-Xlint:deprecation")
}
