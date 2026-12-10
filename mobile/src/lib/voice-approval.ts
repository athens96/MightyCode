/**
 * Strict voice-command parser for mobile approval cards (`MC-292`).
 * Accepts ONLY exact short allow/deny words in Korean, English, Japanese, and Chinese so normal speech never triggers an approval.
 */

import { t } from '@/lib/i18n';
import en from '@/locales/en.json';
import ja from '@/locales/ja.json';
import ko from '@/locales/ko.json';
import zh from '@/locales/zh.json';

export type VoiceApprovalDecision = 'allow' | 'deny';

const ALL_BUNDLES = [ko, en, ja, zh] as const;

function splitWords(csv: string): string[] {
  return csv
    .split(',')
    .map((w) => w.trim().toLowerCase())
    .filter((w) => w.length > 0);
}

function buildWordSet(key: 'permission.voice.allowWords' | 'permission.voice.denyWords'): Set<string> {
  const words = new Set<string>();
  for (const bundle of ALL_BUNDLES) {
    for (const word of splitWords(bundle[key])) {
      words.add(word);
    }
  }
  return words;
}

const ALLOW_WORDS = buildWordSet('permission.voice.allowWords');
const DENY_WORDS = buildWordSet('permission.voice.denyWords');

/** Returns `'allow'`, `'deny'`, or `null` when `transcript` is not an exact short approval command. */
export function parseVoiceApprovalCommand(transcript: string): VoiceApprovalDecision | null {
  const cleaned = transcript
    .trim()
    .replace(/^[.,!?。！？、\s]+|[.,!?。！？、\s]+$/g, '')
    .toLowerCase();
  if (!cleaned || /\s/.test(cleaned)) return null;
  if (ALLOW_WORDS.has(cleaned) || splitWords(t('permission.voice.allowWords')).includes(cleaned)) return 'allow';
  if (DENY_WORDS.has(cleaned) || splitWords(t('permission.voice.denyWords')).includes(cleaned)) return 'deny';
  return null;
}
