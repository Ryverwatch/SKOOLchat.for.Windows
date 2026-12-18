plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

// The cloud build passes its run number so every build gets a higher version.
val buildNumber = (project.findProperty("buildNumber") as String?)?.toIntOrNull() ?: 1

android {
    namespace = "com.skoolchat.app"
    compileSdk = 34

    // Every build is signed with the same key, so new versions can install over old ones.
    signingConfigs {
        getByName("debug") {
            storeFile = file("../skoolchat.keystore")
            storePassword = "skoolchat123"
            keyAlias = "skoolchat"
            keyPassword = "skoolchat123"
        }
    }

    buildFeatures {
        buildConfig = true
    }

    defaultConfig {
        applicationId = "com.skoolchat.app"
        minSdk = 24
        targetSdk = 34
        versionCode = buildNumber
        versionName = "1.$buildNumber"
    }

    buildTypes {
        release {
            isMinifyEnabled = false
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
    }
}
