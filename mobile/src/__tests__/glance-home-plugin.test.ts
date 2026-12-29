// MC-418. Exercise the actual prebuild plugin against an existing Live Activity target as well
// as a new app's plist files. Signing into EAS and running an iPhone aren't required here.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import plist from '@expo/plist';
import { XML } from 'expo/config-plugins';

type Mod = (input: object) => Promise<{ modResults: Record<string, unknown> }>;
const withWidget = require('../../plugins/with-ios-live-activity') as (config: object) => {
  mods: { ios: { dangerous: Mod; infoPlist: Mod; entitlements: Mod; xcodeproj: Mod } };
  extra: { eas: { build: { experimental: { ios: { appExtensions: object[] } } } } };
};
const projectRoot = path.join(__dirname, '..', '..');
const appGroup = 'group.dev.example.app.glance';
const groups = 'com.apple.security.application-groups';
const keychain = 'keychain-access-groups';
const target = 'MightyLiveActivity';

function projectConfig() {
  return withWidget({
    name: 'Example',
    version: '0.8.4',
    ios: { bundleIdentifier: 'dev.example.app', buildNumber: '8004' },
  });
}

it('gives the app and widget the same display-only container without changing the default keychain', async () => {
  const config = projectConfig();
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'mighty-home-widget-'));
  const modRequest = { projectRoot, platformProjectRoot: dir };
  const extension = path.join(dir, target);
  const mods = config.mods.ios;
  try {
    const settings = { [keychain]: ['existing'], [groups]: ['group.keep', appGroup] };
    const app = await mods.entitlements({ ...config, modRequest, modResults: settings });
    expect(app.modResults[groups]).toEqual(['group.keep', appGroup]);
    expect(app.modResults[keychain]).toEqual([
      '$(AppIdentifierPrefix)dev.example.app', 'existing', '$(AppIdentifierPrefix)dev.example.app.live',
    ]);
    const info = await mods.infoPlist({ ...config, modRequest, modResults: {} });
    expect(info.modResults).toMatchObject({ NSSupportsLiveActivities: true, MightyGlanceAppGroup: appGroup });
    await mods.dangerous({ ...config, modRequest, modResults: {} });
    const read = (name: string) => plist.parse(fs.readFileSync(path.join(extension, name), 'utf8'));
    expect(read('Info.plist')).toMatchObject({
      MightyGlanceAppGroup: appGroup, CFBundleShortVersionString: '0.8.4', CFBundleVersion: '8004',
      NSExtension: { NSExtensionPointIdentifier: 'com.apple.widgetkit-extension' },
    });
    expect(read(target + '.entitlements')).toMatchObject({
      [groups]: [appGroup], [keychain]: ['$(AppIdentifierPrefix)dev.example.app.live'],
    });
    expect(config.extra.eas.build.experimental.ios.appExtensions).toEqual([{
      targetName: target, bundleIdentifier: 'dev.example.app.LiveActivity', entitlements: { [groups]: [appGroup] },
    }]);
    for (const file of ['MightyHomeSnapshot.swift', 'MightyHomeWidget.swift', 'MightyLiveActivityWidget.swift', 'MightyHomeIcon.png']) {
      expect(fs.statSync(path.join(extension, file)).size).toBeGreaterThan(0);
    }
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

it('adds missing widget sources and icon only once when prebuilding over the old extension', async () => {
  const config = projectConfig();
  const project = require('xcode').project('fixture.pbxproj');
  const sources = { files: [] as { comment: string }[] };
  const resources = { files: [] as { comment: string }[] };
  const current = ['MightyLiveActivityWidget.swift', 'MightyLiveActivityAttributes.swift', 'MightyLiveRemote.swift', 'Localizable.xcstrings'];
  const refs = {};
  project.hash = { project: { objects: {
    PBXGroup: { group: { name: target, children: current.map((comment) => ({ comment })) } },
    PBXNativeTarget: { existing: {
      name: '"MightyLiveActivity"',
      buildPhases: [{ value: 'swift', comment: 'Sources' }, { value: 'res', comment: 'Resources' }],
    } },
    PBXFileReference: refs, PBXBuildFile: {},
    PBXSourcesBuildPhase: { swift: sources, swift_comment: 'Sources' },
    PBXResourcesBuildPhase: { res: resources, res_comment: 'Resources' },
  } } };
  const prebuild = () => config.mods.ios.xcodeproj({ ...config, modRequest: {}, modResults: project });
  await prebuild();
  await prebuild();
  expect(sources.files.map((file) => file.comment)).toEqual(['MightyHomeSnapshot.swift in Sources', 'MightyHomeWidget.swift in Sources']);
  expect(resources.files.map((file) => file.comment)).toEqual(['MightyHomeIcon.png in Resources']);
  const added = Object.values(refs).filter((value) => typeof value === 'object');
  expect(added).toContainEqual(expect.objectContaining({ lastKnownFileType: 'image.png' }));
  for (const ref of added) expect(Object.values(ref as object)).not.toContain(undefined);
});

const moduleRoot = path.join(projectRoot, 'modules', 'live-progress');
const android = path.join(moduleRoot, 'android', 'src', 'main');

it('keeps the Android home widget internal and separate from notification actions', async () => {
  const manifest = await XML.readXMLAsync({ path: path.join(android, 'AndroidManifest.xml') });
  expect(manifest).toMatchObject({ manifest: { application: [{ receiver: expect.arrayContaining([
    expect.objectContaining({
      $: expect.objectContaining({
        'android:name': 'dev.mightycode.liveprogress.MightyHomeWidget', 'android:exported': 'false',
      }),
      'meta-data': [{ $: { 'android:name': 'android.appwidget.provider', 'android:resource': '@xml/mighty_glance_provider' } }],
    }),
  ]) }] } });
  for (const folder of ['xml', 'xml-v31']) {
    const provider = await XML.readXMLAsync({ path: path.join(android, 'res', folder, 'mighty_glance_provider.xml') });
    expect(provider).toMatchObject({ 'appwidget-provider': { $: {
      'android:widgetCategory': 'home_screen', 'android:resizeMode': 'horizontal|vertical', 'android:updatePeriodMillis': '0',
      'android:initialLayout': '@layout/mighty_glance_progress',
      // MC-570: down to 2x2.
      'android:minResizeWidth': '110dp', 'android:minResizeHeight': '100dp',
    } } });
  }
});

// MC-475: the Android widget was redesigned (limits, rings and tasks layouts) and the iPhone widget was not, so the two
// platforms no longer share one label set. Each platform must still carry every one of its labels in every language.
it.each([['en', ''], ['ko', '-ko'], ['ja', '-ja'], ['zh-Hans', '-zh']])(
  'supplies every home-widget label on both platforms in %s',
  async (language, qualifier) => {
    const read = async (folder: string) => (await XML.readXMLAsync({
      path: path.join(android, 'res', folder, 'mighty_glance.xml'),
    }) as { resources: { string: { _: string; $: { name: string } }[] } }).resources.string;
    const base = (await read('values')).map((s) => s.$.name).sort();
    const strings = await read('values' + qualifier);
    expect(strings.map((s) => s.$.name).sort()).toEqual(base);
    for (const { _ } of strings) expect(_.trim()).not.toBe('');

    const catalog = JSON.parse(fs.readFileSync(path.join(moduleRoot, 'widget', 'Localizable.xcstrings'), 'utf8'));
    for (const key of Object.keys(catalog.strings).filter((k) => k.startsWith('glance.'))) {
      expect(catalog.strings[key].localizations[language].stringUnit.value.trim()).not.toBe('');
    }
  },
);
