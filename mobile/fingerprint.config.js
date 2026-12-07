// The runtime fingerprint decides which installed APKs an over-the-air bundle may go to
// (runtimeVersion policy "fingerprint" in app.json, docs/release.md "폰 앱 번들 업데이트").
// app.config.js stamps every release's VERSION into version, android.versionCode and ios.buildNumber.
// Those change with each release while the native code may not, so they stay out of the fingerprint;
// any real native change (a module, a plugin, a permission, an Expo upgrade) still changes it.
// google-services.json lives outside the repository (GOOGLE_SERVICES_JSON, app.config.js), and the fingerprint
// records it by its path relative to the project, which differs inside the build's work folder; it is left out,
// so a changed Firebase config needs a new APK by hand. `.omc` folders are agent session state a hook may leave
// next to the files it worked on; they are never part of the app.
const { SourceSkips } = require('expo/fingerprint');

/** @type {import('expo/fingerprint').Config} */
module.exports = {
  sourceSkips: SourceSkips.ExpoConfigVersions,
  ignorePaths: ['**/google-services.json', '**/.omc/**'],
};
