import type { Translate } from '../i18n/locale';
import type { Target } from './assistantModel';

export const scenarios = ['web', 'app', 'chat'] as const;
export type Scenario = typeof scenarios[number];
export interface ComputerTask { scenario: Scenario; subject: string }

export function canUseComputer(target?: Target): boolean {
  return !!target && target.botHandle === undefined && supportsComputerMode(target.provider, target.permissionMode);
}

export function supportsComputerMode(provider: string, mode: string): boolean {
  if (provider === 'codex') return ['onRequest', 'fullAccess'].includes(mode);
  return provider === 'claude' && ['acceptEdits', 'auto', 'fullAccess'].includes(mode);
}

export function applications(mac: boolean): readonly string[] {
  return mac ? ['calculator', 'textedit', 'notes', 'calendar', 'reminders'] : ['calculator', 'notepad', 'paint', 'word', 'excel'];
}

// Lightweight form validation. The host also checks the resolved address and all browser requests at execution.
export function validSubject({ scenario, subject }: ComputerTask, mac: boolean) {
  if (!subject || subject !== subject.trim() || /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/u.test(subject)) return false;
  if (scenario === 'app') return applications(mac).includes(subject);
  if (scenario === 'chat') return Array.from(subject).length <= 100;
  if (!/^https:\/\//i.test(subject) || /[\s\\]/.test(subject) || subject.length > 2048) return false;
  try {
    const url = new URL(subject);
    return !url.username && !url.password && !url.port && url.hostname.includes('.')
      && !/(\.local|\.internal|\.localhost|\.\d+|\.)$/i.test(url.hostname)
      && ![...url.searchParams.keys()].some((k) => /token|password|session|secret|signature|api[_-]?key/i.test(k));
  } catch { return false; }
}

/** Form input stays local until the usual send action. Only the human may approve a resulting tool request. */
export function computerRequest(t: Translate, target: Target | undefined, task: ComputerTask, text: string, mac: boolean) {
  if (!canUseComputer(target) || !validSubject(task, mac)) return '';
  const subject = JSON.stringify(task.subject);
  return t('jarvis.computer.prompt.' + task.scenario, { subject }) + '\n' + text;
}
