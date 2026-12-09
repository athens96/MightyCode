// The iOS Live Activity of a running task (MC-286): the widget extension that draws it on the lock screen and in the
// Dynamic Island, built as the MightyLiveActivity target of the generated Xcode project.
//
// The sources are tracked under modules/live-progress: the widget's SwiftUI and String Catalog in widget/, and the
// activity's attributes in ios/MightyLiveActivityAttributes.swift, which the module compiles too (ActivityKit matches the
// app's and the widget's copy by the type's name). This plugin copies them into ios/MightyLiveActivity, writes the
// extension's Info.plist with the app's version, adds the target and embeds it in the app, and sets
// NSSupportsLiveActivities. It also names the extension for EAS so a release build signs it.
//
// MC-287: the app and the widget share a keychain group (`<team>.<app bundle id>.live`) where the app keeps each pairing's push
// key for the widget, which opens the updates the paired computers send through the relay while the app is closed
// (ios/MightyLiveRemote.swift, compiled into both). Both targets get the group in their entitlements and its full name in their
// Info.plist (`MightyLiveKeychainGroup`). The app's own group stays first in its list, so the keychain items it keeps today
// (expo-secure-store) stay in its default group.
//
// A prebuild over an ios/ folder that already has the widget target leaves the target as it is: run `npx expo prebuild --clean`
// after this plugin changed.
const fs = require('node:fs');
const path = require('node:path');
const { withDangerousMod, withEntitlementsPlist, withInfoPlist, withXcodeProject } = require('expo/config-plugins');

const TARGET = 'MightyLiveActivity';
const DEPLOYMENT_TARGET = '16.4';
const MODULE_DIR = path.join('modules', 'live-progress');
/** Copied into ios/MightyLiveActivity; `phase` is the build phase that takes the file. */
const FILES = [
  { from: path.join('widget', 'MightyLiveActivityWidget.swift'), phase: 'sources' },
  { from: path.join('ios', 'MightyLiveActivityAttributes.swift'), phase: 'sources' },
  { from: path.join('ios', 'MightyLiveRemote.swift'), phase: 'sources' },
  { from: path.join('widget', 'Localizable.xcstrings'), phase: 'resources' },
];

function widgetBundleId(config) {
  const app = config.ios && config.ios.bundleIdentifier;
  if (!app) throw new Error('with-ios-live-activity: ios.bundleIdentifier is missing.');
  return `${app}.LiveActivity`;
}

/** The keychain group the app and the widget share, as Xcode expands it at signing. */
function sharedKeychainGroup(config) {
  const app = config.ios && config.ios.bundleIdentifier;
  if (!app) throw new Error('with-ios-live-activity: ios.bundleIdentifier is missing.');
  return `$(AppIdentifierPrefix)${app}.live`;
}

function xmlText(value) {
  return String(value).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
}

/** The extension's Info.plist: its version must be the app's, which Expo writes into the app's plist as is. */
function widgetInfoPlist(config) {
  const version = xmlText(config.version || '1.0.0');
  const build = xmlText((config.ios && config.ios.buildNumber) || '1');
  return `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>$(DEVELOPMENT_LANGUAGE)</string>
  <key>CFBundleDisplayName</key>
  <string>${xmlText(config.name || TARGET)}</string>
  <key>CFBundleExecutable</key>
  <string>$(EXECUTABLE_NAME)</string>
  <key>CFBundleIdentifier</key>
  <string>$(PRODUCT_BUNDLE_IDENTIFIER)</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>$(PRODUCT_NAME)</string>
  <key>CFBundlePackageType</key>
  <string>$(PRODUCT_BUNDLE_PACKAGE_TYPE)</string>
  <key>CFBundleShortVersionString</key>
  <string>${version}</string>
  <key>CFBundleVersion</key>
  <string>${build}</string>
  <key>MightyLiveKeychainGroup</key>
  <string>${xmlText(sharedKeychainGroup(config))}</string>
  <key>NSExtension</key>
  <dict>
    <key>NSExtensionPointIdentifier</key>
    <string>com.apple.widgetkit-extension</string>
  </dict>
</dict>
</plist>
`;
}

/** The widget's entitlements: only the shared group. */
function widgetEntitlements(config) {
  return `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>keychain-access-groups</key>
  <array>
    <string>${xmlText(sharedKeychainGroup(config))}</string>
  </array>
</dict>
</plist>
`;
}

function withLiveActivityInfoPlist(config) {
  return withInfoPlist(config, (next) => {
    next.modResults.NSSupportsLiveActivities = true;
    next.modResults.MightyLiveKeychainGroup = sharedKeychainGroup(next);
    return next;
  });
}

/** The app's keychain groups: its own first (the default for what it keeps), then the one it shares with the widget. */
function withSharedKeychain(config) {
  return withEntitlementsPlist(config, (next) => {
    const own = `$(AppIdentifierPrefix)${next.ios.bundleIdentifier}`;
    const shared = sharedKeychainGroup(next);
    const groups = Array.isArray(next.modResults['keychain-access-groups']) ? next.modResults['keychain-access-groups'] : [];
    const others = groups.filter((group) => group !== own && group !== shared);
    next.modResults['keychain-access-groups'] = [own, ...others, shared];
    return next;
  });
}

function withWidgetFiles(config) {
  return withDangerousMod(config, [
    'ios',
    (next) => {
      const { projectRoot, platformProjectRoot } = next.modRequest;
      const dir = path.join(platformProjectRoot, TARGET);
      fs.mkdirSync(dir, { recursive: true });
      for (const file of FILES) {
        fs.copyFileSync(path.join(projectRoot, MODULE_DIR, file.from), path.join(dir, path.basename(file.from)));
      }
      fs.writeFileSync(path.join(dir, 'Info.plist'), widgetInfoPlist(next));
      fs.writeFileSync(path.join(dir, `${TARGET}.entitlements`), widgetEntitlements(next));
      return next;
    },
  ]);
}

function quoted(value) {
  return `"${value}"`;
}

// Whether the project already has the widget target. The xcode library writes the name quoted (`"MightyLiveActivity"`), and
// `pbxTargetByName` compares it unquoted, so a prebuild over an existing ios/ folder would add the target again.
function hasWidgetTarget(project) {
  const targets = project.pbxNativeTargetSection();
  return Object.keys(targets).some((key) => {
    const target = targets[key];
    return target && typeof target === 'object' && String(target.name).replace(/"/g, '') === TARGET;
  });
}

function withWidgetTarget(config) {
  const bundleId = widgetBundleId(config);
  return withXcodeProject(config, (next) => {
    const project = next.modResults;
    if (hasWidgetTarget(project)) return next;
    const objects = project.hash.project.objects;
    // A fresh Expo project has no target dependencies yet; `addTarget` needs both sections to link the app to the widget.
    objects.PBXTargetDependency = objects.PBXTargetDependency || {};
    objects.PBXContainerItemProxy = objects.PBXContainerItemProxy || {};

    const app = project.getFirstTarget();
    const target = project.addTarget(TARGET, 'app_extension', TARGET, bundleId);

    // The files, in a group of their own at the top of the project.
    const names = FILES.map((file) => path.basename(file.from));
    const group = project.addPbxGroup([...names, 'Info.plist'], TARGET, TARGET);
    project.addToPbxGroup(group.uuid, project.getFirstProject().firstProject.mainGroup);
    // The xcode library knows no String Catalog type, and leaves unknown fields as the word `undefined` in the file.
    const refs = project.pbxFileReferenceSection();
    const ours = new Set([...names, 'Info.plist', `${TARGET}.appex`]);
    for (const key of Object.keys(refs)) {
      const ref = refs[key];
      if (!ref || typeof ref !== 'object' || !ours.has(String(ref.path).replace(/"/g, ''))) continue;
      if (String(ref.path).replace(/"/g, '') === 'Localizable.xcstrings') ref.lastKnownFileType = 'text.json.xcstrings';
      for (const field of Object.keys(ref)) if (ref[field] === undefined || ref[field] === 'undefined') delete ref[field];
    }
    const byPhase = (phase) => FILES.filter((file) => file.phase === phase).map((file) => path.basename(file.from));
    project.addBuildPhase(byPhase('sources'), 'PBXSourcesBuildPhase', 'Sources', target.uuid);
    project.addBuildPhase(byPhase('resources'), 'PBXResourcesBuildPhase', 'Resources', target.uuid);
    project.addBuildPhase([], 'PBXFrameworksBuildPhase', 'Frameworks', target.uuid);

    // Embed the widget before the app's script phases: after them Xcode reports a dependency cycle.
    const phases = objects.PBXNativeTarget[app.uuid].buildPhases;
    const embed = phases.pop();
    const resources = phases.findIndex((phase) => phase.comment === 'Resources');
    phases.splice(resources >= 0 ? resources + 1 : phases.length, 0, embed);
    const copyPhase = objects.PBXCopyFilesBuildPhase && objects.PBXCopyFilesBuildPhase[embed.value];
    if (copyPhase) {
      copyPhase.name = quoted('Embed Foundation Extensions');
      embed.comment = 'Embed Foundation Extensions';
    }

    const list = objects.XCConfigurationList[target.pbxNativeTarget.buildConfigurationList];
    for (const { value } of list.buildConfigurations) {
      const configuration = objects.XCBuildConfiguration[value];
      const debug = configuration.name === 'Debug';
      Object.assign(configuration.buildSettings, {
        APPLICATION_EXTENSION_API_ONLY: 'YES',
        CLANG_ENABLE_MODULES: 'YES',
        CODE_SIGN_ENTITLEMENTS: quoted(`${TARGET}/${TARGET}.entitlements`),
        CODE_SIGN_STYLE: 'Automatic',
        CURRENT_PROJECT_VERSION: quoted((next.ios && next.ios.buildNumber) || '1'),
        DEBUG_INFORMATION_FORMAT: debug ? 'dwarf' : quoted('dwarf-with-dsym'),
        GENERATE_INFOPLIST_FILE: 'NO',
        INFOPLIST_FILE: quoted(`${TARGET}/Info.plist`),
        IPHONEOS_DEPLOYMENT_TARGET: DEPLOYMENT_TARGET,
        LOCALIZATION_PREFERS_STRING_CATALOGS: 'YES',
        MARKETING_VERSION: quoted(next.version || '1.0.0'),
        PRODUCT_NAME: quoted('$(TARGET_NAME)'),
        SWIFT_EMIT_LOC_STRINGS: 'YES',
        SWIFT_OPTIMIZATION_LEVEL: quoted(debug ? '-Onone' : '-O'),
        SWIFT_VERSION: '5.0',
        TARGETED_DEVICE_FAMILY: quoted('1,2'),
        ...(debug ? { SWIFT_ACTIVE_COMPILATION_CONDITIONS: 'DEBUG' } : { SWIFT_COMPILATION_MODE: 'wholemodule' }),
      });
    }
    return next;
  });
}

/** EAS signs app extensions it is told about (credentials for the widget's bundle id). */
function withEasExtension(config) {
  const extra = config.extra || {};
  const eas = extra.eas || {};
  const build = eas.build || {};
  const experimental = build.experimental || {};
  const ios = experimental.ios || {};
  const others = (ios.appExtensions || []).filter((entry) => entry.targetName !== TARGET);
  return {
    ...config,
    extra: {
      ...extra,
      eas: {
        ...eas,
        build: {
          ...build,
          experimental: {
            ...experimental,
            ios: {
              ...ios,
              appExtensions: [...others, { targetName: TARGET, bundleIdentifier: widgetBundleId(config), entitlements: {} }],
            },
          },
        },
      },
    },
  };
}

module.exports = function withIosLiveActivity(config) {
  return withWidgetTarget(withWidgetFiles(withSharedKeychain(withLiveActivityInfoPlist(withEasExtension(config)))));
};
