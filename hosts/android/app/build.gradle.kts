import groovy.json.JsonSlurper

plugins {
    id("com.github.jk1.dependency-license-report") version "3.1.5"
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

// Relative to this Gradle root (hosts/android): the nsh checkout next to iptv-rs.
val nshJava: File = rootProject.file(providers.gradleProperty("nsh.java").get())
// Filled by tools/sync-host.sh from the NSH build of the Rust crate.
val nshOut = layout.buildDirectory.dir("nsh").get().asFile
val nshConfig = rootProject.file("../../crates/iptv-app/nsh.json")

val appVersion: String = System.getenv("VERSION")
    ?: (JsonSlurper().parse(nshConfig) as Map<*, *>)["version"] as String

// tools/ci/version.py's android_version_code: one code per version, so a
// rerun or a manual build never produces a lower one (which would stall every
// later in-app update). CI passes it as IPTV_ANDROID_VERSION_CODE; a build
// given a different one fails. A development version that is not x.y.z[-alpha.N|-beta.N] gets 1.
fun androidVersionCode(version: String): Int {
    val match = Regex("""(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-(alpha|beta)\.([1-9][0-9]*))?""")
        .matchEntire(version) ?: return 1
    val major = match.groupValues[1].toLong()
    val minor = match.groupValues[2].toLong()
    val patch = match.groupValues[3].toLong()
    val kind = match.groupValues[4]
    val number = match.groupValues[5].takeIf { it.isNotEmpty() }?.toLong() ?: 0L
    val expanded = major > 0 || minor >= 3
    require(major <= 209 && minor <= 99 && patch <= 999 &&
        (kind != "alpha" || number <= (if (expanded) 99 else 1)) &&
        (kind != "beta" || number <= 98)) {
        "version $version exceeds the Android version-code allocation"
    }
    val stage = when (kind) {
        "alpha" -> number - 1
        "beta" -> if (expanded) 100 + number else number
        else -> if (expanded) 199L else 99L
    }
    val train = major * 100_000 + minor * 1_000 + patch
    val code = if (expanded) 10_300_000 + (train - 3_000) * 200 + stage else 10_000_000 + train * 100 + stage
    require(code <= 2_100_000_000) {
        "version $version exceeds the Android version-code allocation"
    }
    return code.toInt()
}
val appVersionCode: Int = androidVersionCode(appVersion).also { code ->
    val given = System.getenv("IPTV_ANDROID_VERSION_CODE")?.toInt()
    require(given == null || given == code) {
        "IPTV_ANDROID_VERSION_CODE $given is not $code, the code of version $appVersion"
    }
}

// How `release` is signed: "distribution", "unsigned", "debug" or null (none
// chosen: its tasks fail rather than fall back to the debug key unasked).
val releaseSigning: String? = when {
    System.getenv("IPTV_UNSIGNED_RELEASE") == "1" -> "unsigned"
    System.getenv("KEYSTORE_PATH") != null -> "distribution"
    System.getenv("IPTV_DEBUG_SIGNED_RELEASE") == "1" -> "debug"
    else -> null
}

// Disposable validation can never replace the installed application, including
// when an operator accidentally points the test at a non-disposable device.
val validationAppId = System.getenv("IPTV_VALIDATION_APP_ID")
val disposableAppId = "com.hantekllc.iptvrs.validation"
require(validationAppId == null || validationAppId == disposableAppId) {
    "IPTV_VALIDATION_APP_ID must be com.hantekllc.iptvrs.validation"
}

// Standard Android renderer: full Screens TSX by default, explicit verified TSX rollback.
val rawAndroidRenderer = System.getenv("PATINA_ANDROID_RENDERER")
val androidRenderer: String = (rawAndroidRenderer ?: "mixed-screens").also {
    require(it == "mixed-screens" || it == "previous-tsx") {
        "PATINA_ANDROID_RENDERER must be mixed-screens or previous-tsx, got '$it'"
    }
}

// Opt-in local debug TSX host integration (mixed/android/build_host_apk.py).
// Uses an isolated package ID and staging dir; never allowed on release builds.
val mixedTsxPilot = System.getenv("IPTV_MIXED_TSX_PILOT") == "1"
require(!(mixedTsxPilot && validationAppId != null)) {
    "IPTV_MIXED_TSX_PILOT=1 cannot be combined with IPTV_VALIDATION_APP_ID"
}
require(!(mixedTsxPilot && rawAndroidRenderer == "previous-tsx")) {
    "IPTV_MIXED_TSX_PILOT=1 cannot be combined with PATINA_ANDROID_RENDERER=previous-tsx"
}
// Verified guides are compiled into a single debug overlay. Never mutate the
// staged stock assets shared with the other build types.
val guidePackages = System.getenv("IPTV_ANDROID_GUIDES")
val guideAssets = layout.buildDirectory.dir("generated/guideAssets")
guidePackages?.let { packages ->
    require(validationAppId == disposableAppId && androidRenderer == "mixed-screens") {
        "IPTV_ANDROID_GUIDES requires the disposable mixed-screens validation app"
    }
    val compileGuides = tasks.register<Exec>("compileValidationGuides") {
        val output = guideAssets.get().file("nsh/bundle.nshc").asFile
        outputs.file(output)
        // Recheck both archive pins on every validation build.
        outputs.upToDateWhen { false }
        workingDir(rootProject.file("../.."))
        commandLine("python3", "-B", "mixed/android/build_guides.py", packages, output)
    }
    tasks.matching { it.name == "mergeDebugAssets" }.configureEach {
        dependsOn(compileGuides)
    }
}
val nshStageDir: File = if (mixedTsxPilot) {
    System.getenv("IPTV_MIXED_NSH_DIR")
        ?.takeIf { it.isNotBlank() }
        ?.let { file(it) }
        ?: layout.buildDirectory.dir("nsh-mixed").get().asFile
} else {
    nshOut
}
val mixedAbis: List<String>? = if (mixedTsxPilot) {
    System.getenv("IPTV_MIXED_ABI")
        ?.split(",")
        ?.map { it.trim() }
        ?.filter { it.isNotEmpty() }
        ?.takeIf { it.isNotEmpty() }
} else {
    null
}

// Opt in only on disposable debug installs. Never change the shared NSH stage.
val uiUpdater = System.getenv("IPTV_ANDROID_UI_UPDATER")
val updaterAssets = layout.buildDirectory.dir("generated/uiUpdaterAssets")
uiUpdater?.let { config ->
    require(validationAppId == disposableAppId && androidRenderer == "mixed-screens" &&
        guidePackages == null && File(config).isAbsolute) {
        "IPTV_ANDROID_UI_UPDATER requires an absolute path and disposable mixed-screens debug without guides"
    }
    val stageUpdater = tasks.register<Exec>("stageValidationUiUpdater") {
        outputs.dir(updaterAssets)
        outputs.upToDateWhen { false }
        workingDir(rootProject.file("../.."))
        commandLine(
            "python3", "-B", "tools/ci/android_ui_updater.py", config,
            File(nshStageDir, "assets/nsh/app.json"), updaterAssets.get().asFile,
        )
    }
    tasks.matching { it.name == "mergeDebugAssets" }.configureEach {
        dependsOn(stageUpdater)
    }
}

android {
    namespace = "com.hantekllc.iptvrs.host"
    compileSdk = 36

    buildFeatures { buildConfig = true }

    defaultConfig {
        applicationId = "com.hantekllc.iptvrs"
        minSdk = 26
        targetSdk = 36
        testInstrumentationRunner = "com.hantekllc.iptvrs.host.CastPlatformInstrumentation"
        versionCode = appVersionCode
        versionName = appVersion
        buildConfigField("boolean", "MIXED_TSX_PILOT", "false")
        buildConfigField("boolean", "TSX_ASSET_BUNDLE", "true")
        buildConfigField("boolean", "UI_PACKAGES", "false")
        ndk { abiFilters += mixedAbis ?: listOf("x86_64", "arm64-v8a", "armeabi-v7a") }
    }

    signingConfigs {
        if (System.getenv("KEYSTORE_PATH") != null) {
            create("distribution") {
                storeFile = file(System.getenv("KEYSTORE_PATH"))
                storePassword = System.getenv("STORE_PASSWORD")
                keyAlias = System.getenv("KEY_ALIAS")
                keyPassword = System.getenv("KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        getByName("debug") {
            if (mixedTsxPilot) {
                applicationIdSuffix = ".mixed"
                buildConfigField("boolean", "MIXED_TSX_PILOT", "true")
            } else if (validationAppId != null) {
                applicationIdSuffix = ".validation"
                buildConfigField("boolean", "UI_PACKAGES", (uiUpdater != null).toString())
            }
        }
        // What a viewer installs: not debuggable, so ART compiles the host's
        // and Media3's Java instead of interpreting it (a debuggable APK runs
        // it in the slow interpreter: seconds of a cold start on a TV box;
        // measured on a TV box). Signed with the distribution key
        // (KEYSTORE_PATH), or left unsigned for CI's separate signing job
        // (IPTV_UNSIGNED_RELEASE=1). The debug key only on request
        // (IPTV_DEBUG_SIGNED_RELEASE=1, a local install over a debug build);
        // with none of them a release task fails ([releaseSigning]).
        getByName("release") {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = when (releaseSigning) {
                "distribution" -> signingConfigs.getByName("distribution")
                "debug" -> signingConfigs.getByName("debug")
                else -> null
            }
        }
        // Same package identity and signing pipeline, distinct distribution actions.
        create("directRelease") {
            initWith(getByName("release"))
            if (validationAppId != null) {
                applicationIdSuffix = ".validation"
            }
            matchingFallbacks += listOf("release")
        }
        // `release` for measuring (tools/perf-android.sh): profileable from
        // the shell (src/profile/AndroidManifest.xml), so simpleperf works on
        // it, which a release must not be. Debug-signed, so it installs over
        // a debug build and keeps the app's data.
        create("profile") {
            initWith(getByName("release"))
            isDebuggable = false
            signingConfig = signingConfigs.getByName("debug")
            matchingFallbacks += listOf("release")
        }
    }

    sourceSets["main"].java.srcDirs("src/main/kotlin", "src/main/java", nshJava)
    sourceSets["main"].jniLibs.srcDirs(File(nshStageDir, "jniLibs"))
    sourceSets["main"].assets.srcDirs(File(nshStageDir, "assets"))

    if (uiUpdater != null) {
        sourceSets["debug"].assets.srcDir(updaterAssets)
    }
    if (guidePackages != null) {
        sourceSets["debug"].assets.srcDir(guideAssets)
    }
    // Debug builds only: the display-mode experiments' request and probes.
    sourceSets["debug"].java.srcDirs("src/debug/kotlin")

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }

    packaging { jniLibs { useLegacyPackaging = false } }
    lint {
        abortOnError = true
        checkReleaseBuilds = true
        lintConfig = file("lint.xml")
    }
}

androidComponents {
    beforeVariants { variant ->
        if (validationAppId != disposableAppId || variant.buildType != "debug") {
            variant.androidTest.enable = false
        }
    }
}

fun assertStagedNsh(
    stageDir: File,
    expectedRenderer: String,
    expectedAppId: String,
    requireRendererStamp: Boolean,
) {
    require(!File(stageDir, "assets/nsh/assets/nsh-updater.json").exists()) {
        "UI updater configuration belongs only in the disposable debug overlay"
    }
    val rendererFile = File(stageDir, "renderer")
    if (rendererFile.isFile) {
        val actualRenderer = rendererFile.readText().trim()
        if (actualRenderer != expectedRenderer) {
            throw GradleException(
                "Staged Android renderer '$actualRenderer' in $rendererFile does not match " +
                    "requested renderer '$expectedRenderer'. Re-run tools/sync-host.sh.",
            )
        }
    } else if (requireRendererStamp) {
        throw GradleException(
            "Missing staged Android renderer stamp $rendererFile. " +
                "Re-run tools/sync-host.sh or tools/ci/merge-android-native.py.",
        )
    }
    val appJsonFile = File(stageDir, "assets/nsh/app.json")
    if (!appJsonFile.isFile || appJsonFile.length() == 0L) {
        throw GradleException(
            "Missing staged NSH metadata $appJsonFile. Run tools/sync-host.sh first.",
        )
    }
    val parsed = JsonSlurper().parse(appJsonFile) as? Map<*, *>
        ?: throw GradleException("Invalid JSON object in $appJsonFile")
    val actualAppId = parsed["id"] as? String
    if (actualAppId != expectedAppId) {
        throw GradleException(
            "Staged $appJsonFile id='$actualAppId' does not match expected '$expectedAppId'.",
        )
    }
    val bundleFile = File(stageDir, "assets/nsh/bundle.nshc")
    if (!bundleFile.isFile || bundleFile.length() == 0L) {
        throw GradleException(
            "Staged $expectedRenderer host is missing non-empty $bundleFile. Re-run tools/sync-host.sh.",
        )
    }
    val jniLibs = File(stageDir, "jniLibs")
    val hasLibNsh = jniLibs.walkTopDown().any { it.isFile && it.name == "libnsh.so" && it.length() > 0L }
    if (!hasLibNsh) {
        throw GradleException(
            "Missing staged native library libnsh.so under $jniLibs. Run tools/sync-host.sh first.",
        )
    }
}

// A matching renderer stamp alone cannot authenticate reused or merged bytecode.
val verifyPreviousTsx by tasks.registering(Exec::class) {
    val stageDir = nshStageDir
    enabled = androidRenderer == "previous-tsx"
    onlyIf { stageDir.exists() }
    workingDir(rootProject.file("../.."))
    commandLine("python3", "tools/ci/android-verified-ui.py", "verify", File(stageDir, "assets/nsh/bundle.nshc"))
}

val verifyStagedNshAssets by tasks.registering {
    dependsOn(verifyPreviousTsx)
    val stageDir = nshStageDir
    val expectedRenderer = androidRenderer
    val expectedAppId = if (mixedTsxPilot) "com.hantekllc.iptvrs.mixed" else "com.hantekllc.iptvrs"
    val requireStamp = !mixedTsxPilot
    doLast {
        assertStagedNsh(stageDir, expectedRenderer, expectedAppId, requireStamp)
    }
}

val verifyStagedNshIfPresent by tasks.registering {
    dependsOn(verifyPreviousTsx)
    val stageDir = nshStageDir
    val expectedRenderer = androidRenderer
    val expectedAppId = if (mixedTsxPilot) "com.hantekllc.iptvrs.mixed" else "com.hantekllc.iptvrs"
    val requireStamp = !mixedTsxPilot
    onlyIf { stageDir.exists() }
    doLast {
        assertStagedNsh(stageDir, expectedRenderer, expectedAppId, requireStamp)
    }
}

// Fail closed on mismatched staged assets whenever packaging or merging staged inputs.
tasks.matching {
    it.name in setOf(
        "mergeDebugAssets",
        "mergeReleaseAssets",
        "mergeDirectReleaseAssets",
        "mergeProfileAssets",
    )
}.configureEach {
    dependsOn(verifyStagedNshIfPresent)
}
tasks.matching {
    it.name in setOf(
        "packageDebug",
        "packageRelease",
        "packageDirectRelease",
        "packageProfile",
        "bundleDebug",
        "bundleRelease",
        "bundleDirectRelease",
    )
}.configureEach {
    dependsOn(verifyStagedNshAssets)
}

val checkReleaseSigning by tasks.registering {
    val chosen = releaseSigning
    doLast {
        if (chosen == null) {
            throw GradleException(
                "No signing chosen for the release build. Set KEYSTORE_PATH (with " +
                    "STORE_PASSWORD, KEY_ALIAS, KEY_PASSWORD) to sign with the distribution " +
                    "key, IPTV_UNSIGNED_RELEASE=1 for an unsigned build, or " +
                    "IPTV_DEBUG_SIGNED_RELEASE=1 to sign it with the debug key for a " +
                    "local install.",
            )
        }
    }
}
// Every release build (assemble, bundle, install, lint) starts with preReleaseBuild.
tasks.matching { it.name == "preReleaseBuild" || it.name == "preDirectReleaseBuild" }.configureEach { dependsOn(checkReleaseSigning) }

tasks.matching {
    it.name == "preReleaseBuild" || it.name == "preDirectReleaseBuild" || it.name == "preProfileBuild"
}.configureEach {
    doFirst {
        require(!mixedTsxPilot) {
            "IPTV_MIXED_TSX_PILOT=1 is only allowed for local debug builds"
        }
    }
}

tasks.matching { it.name == "preDirectReleaseBuild" }.configureEach {
    doFirst {
        require(validationAppId == null || releaseSigning == "debug") {
            "Direct APK rehearsals require local debug signing"
        }
    }
}

dependencies {
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20250107")
    implementation("androidx.core:core:1.15.0")
    val media3 = "1.11.1"
    implementation("androidx.media3:media3-exoplayer:$media3")
    implementation("androidx.media3:media3-exoplayer-hls:$media3")
    implementation("androidx.media3:media3-exoplayer-dash:$media3")
    implementation("androidx.media3:media3-ui:$media3")
}

licenseReport {
    renderers = arrayOf(
        com.github.jk1.license.render.InventoryHtmlReportRenderer(),
        com.github.jk1.license.render.JsonReportRenderer(),
    )
    configurations = arrayOf("releaseRuntimeClasspath")
    outputDir = layout.buildDirectory.dir("reports/dependency-license").get().asFile.path
}
