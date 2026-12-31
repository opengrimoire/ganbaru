import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { workManagerForegroundServiceFailures } from "../bundle-contracts/android-work-manager.mjs";
import { pluginInvokeArgFailures } from "./android-invoke-args.mjs";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const clientDir = path.resolve(scriptDir, "..", "..");
const androidDir = path.join(clientDir, "src-tauri", "gen", "android");

/** Read one generated Android source file. */
async function readAndroidFile(relativePath) {
  const filePath = path.join(androidDir, relativePath);
  try {
    return await readFile(filePath, "utf8");
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    throw new Error(`read generated Android ${relativePath}: ${message}`);
  }
}

/** Read one generated Android binary resource. */
async function readAndroidBytes(relativePath) {
  const filePath = path.join(androidDir, relativePath);
  try {
    return await readFile(filePath);
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    throw new Error(`read generated Android ${relativePath}: ${message}`);
  }
}

/** Read one client source file outside the generated Android project. */
async function readClientFile(relativePath) {
  const filePath = path.join(clientDir, relativePath);
  try {
    return await readFile(filePath, "utf8");
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    throw new Error(`read client ${relativePath}: ${message}`);
  }
}

/** Require a literal generated-project contract. */
function requireText(source, expected, label, failures) {
  if (!source.includes(expected)) failures.push(`${label} must contain ${JSON.stringify(expected)}`);
}

/** Reject a literal that would widen the generated-project contract. */
function rejectText(source, forbidden, label, failures) {
  if (source.includes(forbidden)) failures.push(`${label} must not contain ${JSON.stringify(forbidden)}`);
}

/** Count non-overlapping literal occurrences. */
function countText(source, value) {
  return source.split(value).length - 1;
}

/** Android notification icon sizes in pixels per density, from the 24 dp status bar icon. */
const APP_NOTIFICATION_ICON_SIZES = [
  ["mdpi", 24],
  ["hdpi", 36],
  ["xhdpi", 48],
  ["xxhdpi", 72],
  ["xxxhdpi", 96],
];

/** Read the app notification icon at every density. */
function readAppNotificationIcons() {
  return Promise.all(
    APP_NOTIFICATION_ICON_SIZES.map(async ([density, size]) => ({
      density,
      size,
      bytes: await readAndroidBytes(`app/src/main/res/drawable-${density}/ic_notification_app.png`),
    })),
  );
}

/** Report an app notification icon that is not a square RGBA PNG of its density's size. */
function appNotificationIconFailures(icons) {
  const failures = [];
  const signature = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  for (const { density, size, bytes } of icons) {
    const valid = bytes.length > 33
      && bytes.subarray(0, 8).equals(signature)
      && bytes.toString("ascii", 12, 16) === "IHDR"
      && bytes.readUInt32BE(16) === size
      && bytes.readUInt32BE(20) === size
      && bytes[24] === 8
      && bytes[25] === 6;
    if (!valid) failures.push(`${density} app notification icon must be a ${size} by ${size} RGBA PNG`);
  }
  return failures;
}

const [
  rootBuild,
  appBuild,
  productionStrings,
  developmentStrings,
  wrapper,
  manifest,
  mainActivity,
  dayTheme,
  nightTheme,
  filePaths,
  backupRules,
  extractionRules,
  launcherIcon,
  appNotificationIcons,
  androidConfigSource,
  androidCapability,
  mobileNotificationManifest,
  mobileNotificationPluginRoot,
  rustBuildTask,
  rustPlugin,
  mobileDocumentsBuild,
  mobileMediaBuild,
  mobileNotificationsBuild,
  mobileDistractionsManifest,
  mobileNotificationsPlugin,
  mobileDistractionsPlugin,
  webViewPermissionPolicy,
  wrapperJar,
  mobileSyncBuild,
  mobileSyncManifest,
  mobileSyncPluginRoot,
  mobileSyncPlugin,
  mobileSyncWorker,
  mobileSyncNative,
  clientCargo,
  mobileUpdatesBuild,
  mobileUpdatesManifest,
  mobileUpdatesPlugin,
  mobileUpdatesFilePaths,
  mobileUpdatesFileProvider,
] =
  await Promise.all([
    readAndroidFile("build.gradle.kts"),
    readAndroidFile("app/build.gradle.kts"),
    readAndroidFile("app/src/main/res/values/strings.xml"),
    readAndroidFile("app/src/debug/res/values/strings.xml"),
    readAndroidFile("gradle/wrapper/gradle-wrapper.properties"),
    readAndroidFile("app/src/main/AndroidManifest.xml"),
    readAndroidFile("app/src/main/java/org/opengrimoire/ganbaru/MainActivity.kt"),
    readAndroidFile("app/src/main/res/values/themes.xml"),
    readAndroidFile("app/src/main/res/values-night/themes.xml"),
    readAndroidFile("app/src/main/res/xml/file_paths.xml"),
    readAndroidFile("app/src/main/res/xml/backup_rules.xml"),
    readAndroidFile("app/src/main/res/xml/data_extraction_rules.xml"),
    readAndroidBytes("app/src/main/res/mipmap-xxxhdpi/ic_launcher.png"),
    readAppNotificationIcons(),
    readClientFile("src-tauri/tauri.android.conf.json"),
    readClientFile("src-tauri/capabilities/android.json"),
    readClientFile(
      "../../crates/ganbaru-mobile-notifications/android/src/main/AndroidManifest.xml",
    ),
    readClientFile("../../crates/ganbaru-mobile-notifications/src/lib.rs"),
    readAndroidFile(
      "buildSrc/src/main/java/org/opengrimoire/ganbaru/kotlin/BuildTask.kt",
    ),
    readAndroidFile(
      "buildSrc/src/main/java/org/opengrimoire/ganbaru/kotlin/RustPlugin.kt",
    ),
    readClientFile("../../crates/ganbaru-mobile-documents/android/build.gradle.kts"),
    readClientFile("../../crates/ganbaru-mobile-media/android/build.gradle.kts"),
    readClientFile("../../crates/ganbaru-mobile-notifications/android/build.gradle.kts"),
    readClientFile("../../crates/ganbaru-mobile-distractions/android/src/main/AndroidManifest.xml"),
    readClientFile(
      "../../crates/ganbaru-mobile-notifications/android/src/main/java/org/opengrimoire/ganbaru/mobile/notifications/MobileNotificationsPlugin.kt",
    ),
    readClientFile(
      "../../crates/ganbaru-mobile-distractions/android/src/main/java/org/opengrimoire/ganbaru/mobile/distractions/MobileDistractionsPlugin.kt",
    ),
    readAndroidFile("app/src/main/java/org/opengrimoire/ganbaru/WebViewPermissionPolicy.kt"),
    readAndroidBytes("gradle/wrapper/gradle-wrapper.jar"),
    readClientFile("../../crates/ganbaru-mobile-sync/android/build.gradle.kts"),
    readClientFile("../../crates/ganbaru-mobile-sync/android/src/main/AndroidManifest.xml"),
    readClientFile("../../crates/ganbaru-mobile-sync/src/lib.rs"),
    readClientFile(
      "../../crates/ganbaru-mobile-sync/android/src/main/java/org/opengrimoire/ganbaru/mobile/sync/MobileSyncPlugin.kt",
    ),
    readClientFile(
      "../../crates/ganbaru-mobile-sync/android/src/main/java/org/opengrimoire/ganbaru/mobile/sync/SyncWorker.kt",
    ),
    readClientFile(
      "../../crates/ganbaru-mobile-sync/android/src/main/java/org/opengrimoire/ganbaru/mobile/sync/SyncNative.kt",
    ),
    readClientFile("src-tauri/Cargo.toml"),
    readClientFile("../../crates/ganbaru-mobile-updates/android/build.gradle.kts"),
    readClientFile("../../crates/ganbaru-mobile-updates/android/src/main/AndroidManifest.xml"),
    readClientFile(
      "../../crates/ganbaru-mobile-updates/android/src/main/java/org/opengrimoire/ganbaru/mobile/updates/MobileUpdatesPlugin.kt",
    ),
    readClientFile(
      "../../crates/ganbaru-mobile-updates/android/src/main/res/xml/ganbaru_update_file_paths.xml",
    ),
    readClientFile(
      "../../crates/ganbaru-mobile-updates/android/src/main/java/org/opengrimoire/ganbaru/mobile/updates/UpdateFileProvider.kt",
    ),
  ]);

const failures = [];
const androidConfig = JSON.parse(androidConfigSource);
const androidCapabilityConfig = JSON.parse(androidCapability);
const androidCapabilityPermissions = androidCapabilityConfig.permissions.filter(
  (permission) => typeof permission === "string",
);

if (androidConfig.plugins?.notification !== undefined) {
  failures.push(
    "Android Tauri config must not configure the notification plugin because its Rust setup expects unit configuration",
  );
}
if (androidCapabilityPermissions.includes("notification:allow-create-channel")) {
  failures.push("Android capability must keep Calendar channel creation behind the native adapter");
}
for (const expected of [
  "notification:allow-is-permission-granted",
  "notification:allow-request-permission",
  "ganbaru-mobile-notifications:allow-calendarChannelStatus",
  "ganbaru-mobile-notifications:allow-scheduleCalendarNotifications",
  "ganbaru-mobile-notifications:allow-pendingCalendarNotifications",
  "ganbaru-mobile-notifications:allow-cancelCalendarNotifications",
  "ganbaru-mobile-notifications:allow-takeCalendarNotificationAction",
  "ganbaru-mobile-notifications:allow-reconcilePomodoroSchedule",
]) {
  if (!androidCapabilityPermissions.includes(expected)) {
    failures.push(`Android capability must include ${JSON.stringify(expected)}`);
  }
}
for (const nativeOnly of [
  "ganbaru-mobile-notifications:allow-updatePomodoroNotification",
  "ganbaru-mobile-notifications:allow-pomodoroNotificationState",
  "ganbaru-mobile-notifications:allow-cancelPomodoroNotification",
  "ganbaru-mobile-notifications:allow-completeFocusNotification",
  "ganbaru-mobile-notifications:allow-attachFocusLifecycle",
]) {
  if (androidCapabilityPermissions.includes(nativeOnly)) {
    failures.push(`Android capability must keep native Focus authority private: ${nativeOnly}`);
  }
}
// Document picker and download commands take app-private paths, so only Rust callers that derive those paths may
// reach them.
for (const permission of androidCapabilityConfig.permissions) {
  const identifier = typeof permission === "string" ? permission : permission.identifier;
  if (identifier.startsWith("ganbaru-mobile-documents:")) {
    failures.push(`Android capability must keep document transfer commands native-only: ${identifier}`);
  }
}
for (const expected of [
  'const PLUGIN_NAME: &str = "ganbaru-mobile-notifications";',
  "tauri::plugin::Builder::new(PLUGIN_NAME)",
]) {
  requireText(
    mobileNotificationPluginRoot,
    expected,
    "mobile notification runtime plugin identifier",
    failures,
  );
}
for (const expected of [
  "android.permission.SCHEDULE_EXACT_ALARM",
  "android.permission.RECEIVE_BOOT_COMPLETED",
  "android.permission.FOREGROUND_SERVICE",
  "android.permission.FOREGROUND_SERVICE_SPECIAL_USE",
  "android.intent.action.BOOT_COMPLETED",
  "android.intent.action.MY_PACKAGE_REPLACED",
  ".PomodoroNotificationReceiver",
  ".PomodoroReminderReceiver",
  ".PomodoroNotificationService",
  'android:foregroundServiceType="specialUse"',
  'android:stopWithTask="false"',
  "android.app.PROPERTY_SPECIAL_USE_FGS_SUBTYPE",
  'android:exported="false"',
]) {
  requireText(mobileNotificationManifest, expected, "mobile notification manifest", failures);
}
rejectText(
  mobileNotificationManifest,
  'android:exported="true"',
  "mobile notification manifest",
  failures,
);

for (const key of ["csp", "devCsp"]) {
  if (androidConfig.app?.security?.[key]?.["frame-src"] !== "'none'") {
    failures.push(`Android ${key} must deny every frame source because the phone shows no embedded pages`);
  }
}
const androidDevCsp = androidConfig.app?.security?.devCsp ?? {};
for (const directive of ["default-src", "script-src", "style-src", "font-src", "connect-src"]) {
  const sources = String(androidDevCsp[directive] ?? "").split(/\s+/u);
  if (sources.some((source) => source.endsWith(":*"))) {
    failures.push(`Android devCsp ${directive} must name the dev server ports instead of any port`);
  }
}
for (const expected of [
  'val appOriginInitScriptRule = "setOf(\\"http://tauri.localhost\\", \\"https://tauri.localhost\\")"',
  'registerInitScriptOriginTask("Release", appOriginInitScriptRule)',
  'it.name.endsWith("ReleaseKotlin")',
  "dependsOn(releaseInitScriptOrigins, releaseChromeClientCallbacks)",
]) {
  requireText(appBuild, expected, "release init script origin restriction", failures);
}

for (const expected of [
  "registerChromeClientCallbackTask(\"Release\")",
  "dependsOn(releaseInitScriptOrigins, releaseChromeClientCallbacks)",
  "dependsOn(debugInitScriptOrigins, debugChromeClientCallbacks)",
]) {
  requireText(appBuild, expected, "generated chrome client callback pin", failures);
}
for (const expected of [
  "Handler(Looper.getMainLooper()).post { installPermissionPolicy(webView) }",
  "webView.webChromeClient = AppOriginChromeClient(",
]) {
  requireText(mainActivity, expected, "WebView permission policy", failures);
}
for (const expected of [
  "if (allowed) delegate.onPermissionRequest(request) else request.deny()",
  "callback?.invoke(origin, false, false)",
]) {
  requireText(webViewPermissionPolicy, expected, "WebView permission policy", failures);
}

requireText(rootBuild, 'classpath("com.android.tools.build:gradle:8.11.0")', "root build", failures);
requireText(
  rootBuild,
  'classpath("org.jetbrains.kotlin:kotlin-gradle-plugin:2.2.10")',
  "root build",
  failures,
);
requireText(wrapper, "gradle-8.14.3-bin.zip", "Gradle wrapper", failures);
// The wrapper verifies the downloaded distribution against the published SHA-256
// (services.gradle.org/distributions/gradle-8.14.3-bin.zip.sha256), and the committed wrapper JAR must stay the
// official Gradle 6.9.x wrapper (services.gradle.org/versions/all lists its checksum) so neither can change unreviewed.
requireText(
  wrapper,
  "distributionSha256Sum=bd71102213493060956ec229d946beee57158dbd89d0e62b91bca0fa2c5f3531",
  "Gradle wrapper",
  failures,
);
const wrapperJarSha256 = createHash("sha256").update(wrapperJar).digest("hex");
if (wrapperJarSha256 !== "e996d452d2645e70c01c11143ca2d3742734a28da2bf61f25c82bdc288c9e637") {
  failures.push("gradle-wrapper.jar must be an official Gradle wrapper with a reviewed checksum");
}

for (const expected of [
  "abstract val execOperations: ExecOperations",
  "var projectDir: String? = null",
  "execOperations.exec {",
  "workingDir(File(projectDir, rootDirRel))",
]) {
  requireText(rustBuildTask, expected, "Android Rust build task", failures);
}
for (const forbidden of ["project.exec {", "project.logger", "project.projectDir"]) {
  rejectText(rustBuildTask, forbidden, "Android Rust build task", failures);
}
requireText(
  rustPlugin,
  "projectDir = project.projectDir.path",
  "Android Rust Gradle plugin",
  failures,
);

for (const [source, label] of [
  [appBuild, "Android app Kotlin compiler"],
  [mobileDocumentsBuild, "mobile documents Kotlin compiler"],
  [mobileMediaBuild, "mobile media Kotlin compiler"],
  [mobileNotificationsBuild, "mobile notifications Kotlin compiler"],
  [mobileSyncBuild, "mobile sync Kotlin compiler"],
  [mobileUpdatesBuild, "mobile updates Kotlin compiler"],
]) {
  requireText(source, "import org.jetbrains.kotlin.gradle.dsl.JvmTarget", label, failures);
  requireText(source, "jvmTarget = JvmTarget.JVM_17", label, failures);
  rejectText(source, "kotlinOptions", label, failures);
}

for (const [expected, label] of [
  ['buildToolsVersion = "35.0.0"', "SDK Build Tools"],
  ["compileSdk = 36", "compile SDK"],
  ['ndkVersion = "30.0.15729638"', "NDK"],
  ["minSdk = 29", "minimum SDK"],
  ["targetSdk = 36", "target SDK"],
  ['applicationIdSuffix = ".dev"', "debug application ID suffix"],
  ['rootProject.file("keystore.properties")', "release signing properties"],
  ['signingConfig = signingConfigs.findByName("release")', "release signing configuration"],
  [
    "if (releaseTaskRequested && !releaseSigningPropertiesFile.isFile && !unsignedReleaseRequested) {",
    "explicit unsigned release opt-in",
  ],
  ['providers.environmentVariable("GANBARU_ANDROID_UNSIGNED_RELEASE").orNull == "true"', "unsigned release flag"],
  ['manifestPlaceholders["usesCleartextTraffic"] = "false"', "production cleartext policy"],
  ["sourceCompatibility = JavaVersion.VERSION_17", "Java source compatibility"],
  ["targetCompatibility = JavaVersion.VERSION_17", "Java target compatibility"],
  ["jvmTarget = JvmTarget.JVM_17", "Kotlin JVM target"],
]) {
  requireText(appBuild, expected, label, failures);
}

for (const expected of [
  '<string name="app_name">Ganbaru</string>',
  '<string name="main_activity_title">Ganbaru</string>',
]) {
  requireText(productionStrings, expected, "production app identity", failures);
}
for (const expected of [
  '<string name="app_name">Ganbaru Dev</string>',
  '<string name="main_activity_title">Ganbaru Dev</string>',
]) {
  requireText(developmentStrings, expected, "development app identity", failures);
}

requireText(manifest, '<uses-permission android:name="android.permission.INTERNET" />', "manifest", failures);
requireText(manifest, '<uses-permission android:name="android.permission.CAMERA" />', "manifest", failures);
requireText(manifest, '<uses-permission android:name="android.permission.RECORD_AUDIO" />', "manifest", failures);
requireText(
  manifest,
  '<uses-permission android:name="android.permission.MODIFY_AUDIO_SETTINGS" />',
  "manifest",
  failures,
);
requireText(manifest, 'android:allowBackup="false"', "manifest", failures);
requireText(manifest, 'android:fullBackupContent="@xml/backup_rules"', "manifest", failures);
requireText(manifest, 'android:dataExtractionRules="@xml/data_extraction_rules"', "manifest", failures);
requireText(manifest, 'android:icon="@mipmap/ic_launcher"', "manifest", failures);
requireText(manifest, 'android:roundIcon="@mipmap/ic_launcher_round"', "manifest", failures);
rejectText(manifest, "LEANBACK_LAUNCHER", "manifest", failures);
rejectText(manifest, "android.software.leanback", "manifest", failures);
if (countText(manifest, "<uses-permission ") !== 4) {
  failures.push(
    "manifest must declare exactly the INTERNET, CAMERA, RECORD_AUDIO, and MODIFY_AUDIO_SETTINGS permissions",
  );
}
failures.push(
  ...(await workManagerForegroundServiceFailures(manifest, path.join(androidDir, "app", "build"))),
);
// Release minification renames a plugin argument class without the annotation, which rejects its command.
failures.push(...(await pluginInvokeArgFailures(path.resolve(clientDir, "..", "..", "crates"))));

requireText(
  mobileSyncManifest,
  '<uses-permission android:name="android.permission.ACCESS_NETWORK_STATE" />',
  "mobile sync manifest",
  failures,
);
if (countText(mobileSyncManifest, "<uses-permission ") !== 1) {
  failures.push("mobile sync manifest must declare only the ACCESS_NETWORK_STATE permission");
}
for (const forbidden of ["<service", "FOREGROUND_SERVICE", 'android:exported="true"']) {
  rejectText(mobileSyncManifest, forbidden, "mobile sync manifest", failures);
}
requireText(mobileSyncBuild, 'implementation("androidx.work:work-runtime:2.12.0")', "mobile sync build", failures);
for (const forbidden of ["setForeground", "ForegroundInfo", "getForegroundInfo"]) {
  rejectText(mobileSyncPlugin, forbidden, "mobile sync plugin", failures);
  rejectText(mobileSyncWorker, forbidden, "mobile sync worker", failures);
}
requireText(mobileSyncPluginRoot, 'const PLUGIN_NAME: &str = "ganbaru-mobile-sync";', "mobile sync plugin identifier", failures);
const nativeLibrary = /^\[lib\]\s*\nname\s*=\s*"([^"]+)"/mu.exec(clientCargo)?.[1];
if (nativeLibrary === undefined) {
  failures.push("client Cargo manifest must name its library");
} else {
  requireText(
    mobileSyncNative,
    `const val NATIVE_LIBRARY = "${nativeLibrary}"`,
    "mobile sync native library name",
    failures,
  );
}
// Background sync scheduling takes the app config directory, so only the Rust sync service may reach it.
for (const permission of androidCapabilityConfig.permissions) {
  const identifier = typeof permission === "string" ? permission : permission.identifier;
  if (identifier.startsWith("ganbaru-mobile-sync:")) {
    failures.push(`Android capability must keep background sync commands native-only: ${identifier}`);
  }
}

const launcherIconSha256 = createHash("sha256").update(launcherIcon).digest("hex");
if (launcherIconSha256 !== "a9f088ecdeb4251c8b85a9a99105bb24e8b02ed60bd11349b2a4bf65646992ec") {
  failures.push("xxxhdpi launcher icon must be regenerated from the Ganbaru icon manifest");
}

failures.push(...appNotificationIconFailures(appNotificationIcons));

for (const expected of [
  "enableEdgeToEdge()",
  "WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout()",
  "GanbaruAndroidInsets",
  "GanbaruAndroidAppearance",
  "ganbaru:android-insets",
  "@JavascriptInterface",
  "WebSettingsCompat.setAlgorithmicDarkeningAllowed(webView.settings, false)",
  "isAppearanceLightNavigationBars = lightTheme",
]) {
  requireText(mainActivity, expected, "Android system-bar inset bridge", failures);
}

for (const [theme, label] of [[dayTheme, "day theme"], [nightTheme, "night theme"]]) {
  requireText(theme, '<item name="android:forceDarkAllowed">false</item>', label, failures);
}

requireText(
  filePaths,
  '<external-files-path name="captured_images" path="Pictures/" />',
  "FileProvider paths",
  failures,
);
rejectText(filePaths, "<external-path", "FileProvider paths", failures);
rejectText(filePaths, 'path="."', "FileProvider paths", failures);

const backupDomains = [
  "root",
  "file",
  "database",
  "sharedpref",
  "external",
  "device_root",
  "device_file",
  "device_database",
  "device_sharedpref",
];
for (const domain of backupDomains) {
  const exclusion = `<exclude domain="${domain}" path="." />`;
  if (countText(backupRules, exclusion) !== 1) {
    failures.push(`legacy backup rules must exclude ${domain} exactly once`);
  }
  if (countText(extractionRules, exclusion) !== 2) {
    failures.push(`data extraction rules must exclude ${domain} from cloud and device transfer`);
  }
}

/** Require a notification route activity that other apps cannot start. */
function requirePrivateRouteActivity(pluginManifest, className, label) {
  const declaration = pluginManifest.match(
    new RegExp(`<activity\\s[^>]*android:name="[^"]*\\.${className}"[^>]*>`, "u"),
  )?.[0];
  if (declaration === undefined) {
    failures.push(`${label} manifest must declare ${className}`);
    return;
  }
  requireText(declaration, 'android:exported="false"', `${label} ${className}`, failures);
}

requirePrivateRouteActivity(
  mobileNotificationManifest,
  "CalendarNotificationRouteActivity",
  "notifications plugin",
);
requirePrivateRouteActivity(
  mobileDistractionsManifest,
  "DistractionsNotificationRouteActivity",
  "distractions plugin",
);
requirePrivateRouteActivity(mobileSyncManifest, "PhoneNoticeRouteActivity", "mobile sync plugin");
for (const [source, label] of [
  [mobileNotificationsPlugin, "notifications plugin"],
  [mobileDistractionsPlugin, "distractions plugin"],
  [mainActivity, "MainActivity"],
]) {
  rejectText(source, "captureAction(", label, failures);
  rejectText(source, "DistractionsNotificationActionStore.capture(", label, failures);
}

// The APK updater is the only source of the install permission, and only the direct APK
// channel includes it; it must keep its receiver private and redirects under Rust's control. Its one
// provider hands the verified APK to Android's install screen, for phones that refuse sessions.
requireText(
  mobileUpdatesManifest,
  '<uses-permission android:name="android.permission.REQUEST_INSTALL_PACKAGES" />',
  "mobile updates manifest",
  failures,
);
if (countText(mobileUpdatesManifest, "<uses-permission ") !== 1) {
  failures.push("mobile updates manifest must declare only the REQUEST_INSTALL_PACKAGES permission");
}
for (const forbidden of ["<receiver", "<activity", "<service", 'android:exported="true"']) {
  rejectText(mobileUpdatesManifest, forbidden, "mobile updates manifest", failures);
}
if (countText(mobileUpdatesManifest, "<provider") !== 1) {
  failures.push("mobile updates manifest must declare only the update file provider");
}
for (const expected of [
  'android:name=".UpdateFileProvider"',
  'android:authorities="${applicationId}.updates.fileprovider"',
  'android:exported="false"',
  'android:resource="@xml/ganbaru_update_file_paths"',
]) {
  requireText(mobileUpdatesManifest, expected, "mobile updates manifest", failures);
}
const sharedUpdatePaths = mobileUpdatesFilePaths.match(/<[a-z-]+-path\b[^>]*>/gu) ?? [];
if (
  sharedUpdatePaths.length !== 1
  || sharedUpdatePaths[0] !== '<cache-path name="apk_update" path="apk-update/" />'
) {
  failures.push("the update file provider must share only the update download folder");
}
requireText(
  mobileUpdatesFileProvider,
  "internal class UpdateFileProvider : FileProvider()\n",
  "update file provider",
  failures,
);
for (const expected of [
  "ContextCompat.RECEIVER_NOT_EXPORTED",
  "instanceFollowRedirects = false",
  "PackageInstaller.SessionParams.MODE_FULL_INSTALL",
]) {
  requireText(mobileUpdatesPlugin, expected, "mobile updates plugin", failures);
}
if (countText(mobileUpdatesPlugin, "ACTION_INSTALL_PACKAGE") !== 1) {
  failures.push("mobile updates plugin must open Android's install screen from one place");
}
for (const forbidden of ["ACTION_VIEW", "FLAG_GRANT_WRITE_URI_PERMISSION"]) {
  rejectText(mobileUpdatesPlugin, forbidden, "mobile updates plugin", failures);
}
requireText(
  clientCargo,
  'ganbaru-mobile-updates = { workspace = true, optional = true }',
  "client Cargo manifest",
  failures,
);

if (failures.length > 0) {
  console.error("Android generated-project contract failed:");
  for (const failure of failures) console.error(`- ${failure}`);
  process.exitCode = 1;
} else {
  console.log("Android generated-project contract passed.");
}
