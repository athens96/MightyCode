import type { RequestSource } from '@/api/types';
import { t } from '@/lib/i18n';

const KEYS: Readonly<Record<string, string>> = {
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
const UNSAFE = /[\p{Cc}\p{Cf}\s]+/gu;

/** A host's `source`, or nothing when it is not one this app can show. */
export function parseRequestSource(raw: unknown): RequestSource | undefined {
  if (typeof raw !== 'object' || raw === null) return undefined;
  const { kind, name } = raw as Record<string, unknown>;
  if (typeof kind !== 'string' || !Object.hasOwn(KEYS, kind)) return undefined;
  const shown = typeof name === 'string' ? Array.from(name.replace(UNSAFE, ' ').trim()).slice(0, 64).join('') : '';
  return shown ? { kind, name: shown } : { kind };
}

/** "휴대폰 · Galaxy": where a request was sent from (MC-523). The entry comes from the host as it is, so it is read again here. */
export function requestSourceLabel(raw: unknown): string | undefined {
  const source = parseRequestSource(raw);
  if (!source) return undefined;
  const kind = t(KEYS[source.kind]!);
  return source.name ? `${kind} · ${source.name}` : kind;
}
