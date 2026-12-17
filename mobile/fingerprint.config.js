// The runtime fingerprint decides which installed APKs an over-the-air bundle may go to
// (runtimeVersion policy "fingerprint" in app.json, docs/release.md "폰 앱 번들 업데이트").
// app.config.js stamps every release's VERSION into version, android.versionCode and ios.buildNumber.
// Those change with each release while the native code may not, so they stay out of the fingerprint;
// any real native change (a module, a plugin, a permission, an Expo upgrade) still changes it.
// google-services.json lives outside the repository (GOOGLE_SERVICES_JSON, app.config.js), and the fingerprint
// records it by its path relative to the project, which differs inside the build's work folder; it is left out,
// so a changed Firebase config needs a new APK by hand. `.omc` folders are agent session state a hook may leave
// next to the files it worked on; they are never part of the app.
// MC-435: @react-native-masked-view/masked-view 0.3.x rewrites its own AndroidManifest.xml inside node_modules from
// its build.gradle every time Gradle configures it (with AGP 7 or later it strips the `package` attribute, as the
// namespace replaces it). Any Gradle run in mobile/android (check-home-widget.sh, Android Studio, expo run:android)
// leaves the installed copy different from a clean install, so the fingerprint on this Mac differed from the one EAS
// works out in its fresh install and `eas build --local` stopped (0.7.7, 0.8.5). The build rewrites the file the
// same way before it compiles, whatever it held, so its installed content never reaches the APK: the package's
// build.gradle, which decides what the build writes, stays in the fingerprint.
const MASKED_VIEW_MANIFEST = '**/@react-native-masked-view/masked-view/android/src/main/AndroidManifest.xml';
const { SourceSkips } = require('expo/fingerprint');

/** @type {import('expo/fingerprint').Config} */
module.exports = {
  sourceSkips: SourceSkips.ExpoConfigVersions,
  ignorePaths: ['**/google-services.json', '**/.omc/**', MASKED_VIEW_MANIFEST],
};
