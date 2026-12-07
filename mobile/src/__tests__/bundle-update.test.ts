import fs from 'node:fs';
import path from 'node:path';
import { bundleUpdateText, bundleVersion } from '@/lib/bundle-update';

describe('bundleVersion', () => {
  it('reads the app config version an expo-updates manifest carries', () => {
    expect(bundleVersion({ id: 'u1', extra: { expoClient: { version: '0.7.5' } } })).toBe('0.7.5');
  });
  it('falls back to a top-level version', () => {
    expect(bundleVersion({ version: ' 0.7.6 ' })).toBe('0.7.6');
  });
  it('treats junk as no version', () => {
    expect(bundleVersion(undefined)).toBeUndefined();
    expect(bundleVersion('0.7.5')).toBeUndefined();
    expect(bundleVersion({ extra: { expoClient: { version: '' } } })).toBeUndefined();
    expect(bundleVersion({ extra: { expoClient: { version: 7 } } })).toBeUndefined();
  });
});

describe('bundleUpdateText', () => {
  it('names the version when the manifest has one', () => {
    expect(bundleUpdateText({ extra: { expoClient: { version: '0.7.5' } } })).toEqual({
      key: 'phone.bundleUpdate.ready',
      params: { version: '0.7.5' },
    });
  });
  it('says only that an update waits otherwise', () => {
    expect(bundleUpdateText(undefined)).toEqual({ key: 'phone.bundleUpdate.readyNoVersion', params: {} });
  });
});

describe('over-the-air configuration', () => {
  const root = path.join(__dirname, '..', '..');
  const app = JSON.parse(fs.readFileSync(path.join(root, 'app.json'), 'utf8')).expo;
  const eas = JSON.parse(fs.readFileSync(path.join(root, 'eas.json'), 'utf8'));

  it('ties bundles to the native fingerprint and our own update server (MC-271)', () => {
    expect(app.runtimeVersion).toEqual({ policy: 'fingerprint' });
    // Not EAS Update: its free plan cannot sign updates, so the app asks our Worker instead.
    expect(app.updates.url).toBe('https://mighty-phone-updates.athens96.workers.dev/android/manifest');
  });
  it('takes only updates signed by the release key', () => {
    expect(app.updates.codeSigningMetadata).toEqual({ keyid: 'main', alg: 'rsa-v1_5-sha256' });
    const pem = fs.readFileSync(path.join(root, app.updates.codeSigningCertificate), 'utf8');
    expect(pem).toMatch(/^-----BEGIN CERTIFICATE-----\n[\s\S]+\n-----END CERTIFICATE-----\s*$/);
    // Only the public certificate lives in the repository; the private key is a CI secret.
    expect(pem).not.toMatch(/PRIVATE KEY/);
  });
  it('builds the sideloaded APK without an EAS Update channel', () => {
    expect(eas.build.preview.channel).toBeUndefined();
  });
  it('gives the release build enough Gradle memory for the dex merge', () => {
    expect(app.plugins).toContain('./plugins/with-gradle-memory');
    const withGradleMemory = require(path.join(root, 'plugins', 'with-gradle-memory.js'));
    const { withGradleProperties } = require('expo/config-plugins');
    expect(typeof withGradleMemory).toBe('function');
    expect(typeof withGradleProperties).toBe('function');
  });
  it('keeps release versions out of the fingerprint', () => {
    const config = require(path.join(root, 'fingerprint.config.js'));
    const { SourceSkips } = require('expo/fingerprint');
    expect(config.sourceSkips & SourceSkips.ExpoConfigVersions).toBeTruthy();
    // The Firebase file sits outside the repository at a path that differs in the build's work folder.
    expect(config.ignorePaths).toContain('**/google-services.json');
  });
});
