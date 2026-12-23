import type { RequestSource } from '../store/models';

/** MC-523: the words for where a request was sent from. A kind this build does not know (a newer host's) has none. */
export const RequestSourceKeys: Readonly<Record<string, string>> = {
  desktop: 'transcript.source.desktop',
  phone: 'transcript.source.phone',
  web: 'transcript.source.web',
  computer: 'transcript.source.computer',
  cli: 'transcript.source.cli',
  messenger: 'transcript.source.messenger',
  bot: 'transcript.source.bot',
  automation: 'transcript.source.automation',
  loop: 'transcript.source.loop',
  agent: 'transcript.source.agent',
};

/** "휴대폰 · Galaxy": the kind, then the device's name. Undefined when the request says none (one kept from before MC-523). */
export function requestSourceLabel(source: RequestSource | undefined, t: (key: string) => string): string | undefined {
  const key = source && Object.hasOwn(RequestSourceKeys, source.kind) ? RequestSourceKeys[source.kind] : undefined;
  if (!source || !key) return undefined;
  return source.name ? t(key) + ' · ' + source.name : t(key);
}
