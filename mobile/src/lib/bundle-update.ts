/**
 * The phone app's own over-the-air bundle (expo-updates, docs/release.md "폰 앱 번들 업데이트").
 * A bundle downloaded in the background is used from the next launch; the banner offers to restart now.
 */

/** The version an update's manifest carries (its app config's `version`), or undefined. */
export function bundleVersion(manifest: unknown): string | undefined {
  if (typeof manifest !== 'object' || manifest === null) return undefined;
  const record = manifest as Record<string, unknown>;
  // An expo-updates protocol manifest keeps the app config under extra.expoClient.
  const extra = record.extra as Record<string, unknown> | undefined;
  const client = extra?.expoClient as Record<string, unknown> | undefined;
  const version = client?.version ?? record.version;
  return typeof version === 'string' && version.trim() !== '' ? version.trim() : undefined;
}

/** The banner text for a downloaded bundle waiting for a restart: the locale key and its values. */
export function bundleUpdateText(manifest: unknown): { key: string; params: Record<string, string> } {
  const version = bundleVersion(manifest);
  return version
    ? { key: 'phone.bundleUpdate.ready', params: { version } }
    : { key: 'phone.bundleUpdate.readyNoVersion', params: {} };
}
