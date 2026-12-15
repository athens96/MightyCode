import type { GlanceUsage, MobileSessionSummary, MobileState } from '@/api/types';
import type { GlanceHost } from '@/lib/glance/model';
import type { PairedHost } from '@/store/hosts';

export const now = Date.parse('2026-12-15T05:32:00Z');
export const todayUntil = Date.parse('2026-12-15T15:00:00Z');
export const salt = 'example-install-id';

export function usage(): GlanceUsage {
  return {
    version: 1, day: '2026-12-15', timeZone: 'Asia/Seoul', measuredAt: now, todayUntil,
    models: [
      { provider: 'codex', model: 'gpt-6.3', tokens: 72_000 },
      { provider: 'claude', model: 'sonnet', tokens: 28_000 },
    ],
    quotaState: 'shared',
    quotas: [
      { provider: 'codex', group: 'codex', period: '5h', usedPercent: 72, measuredAt: now, resetsAt: now + 60_000 },
      { provider: 'claude', group: 'claude', period: '5h', usedPercent: 86, measuredAt: now },
    ],
  };
}

export function pane(id: string, fields: Partial<MobileSessionSummary> = {}): MobileSessionSummary {
  return {
    id, workspaceId: 'team', title: 'private prompt', kind: 'claude', status: 'running', terminal: false,
    model: 'gpt-6.3', provider: 'codex', revision: 1, pendingPermissions: 0, pendingQuestions: 0, queued: 0,
    updatedAt: new Date(now).toISOString(), ...fields,
  };
}

export function paired(id = 'computer-local'): PairedHost {
  return {
    id, name: 'Studio', serverId: 'server', hostId: 'computer', appVersion: '0.8.4', hostPublicKeyB64: 'public',
    relayUrl: 'https://example.invalid', pairedAt: '2026-12-01T10:12:00Z',
  };
}

export function state(): MobileState {
  return {
    protocol: 1, revision: 10, hostName: 'Studio', workspaces: [{ id: 'team', name: 'Mighty', path: '/private/team' }],
    sessions: [
      pane('pane-approval', { title: 'Tests', titleMode: 'fixed', pendingQuestions: 2, pendingPermissions: 1 }),
      pane('pane-app'),
      pane('pane-waiting', { waiting: { agents: 2, others: 0, commands: 0, total: 2 } }),
    ],
    botsRevision: 1, loopsRevision: 1, glanceRevision: 1,
  };
}

export function host(id = 'computer-local'): GlanceHost {
  const { pairedAt, name } = paired(id);
  return { id, name, pairedAt, checkedAt: now, state: state(), usage: usage() };
}
