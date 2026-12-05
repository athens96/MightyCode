// UX regression tests for v0.7.1 desktop pane computer-use header & permission guidance.
import { describe, expect, it } from 'vitest';
import type { Card } from '../cards/types';
import type { RunSession } from '../store/models';
import { detectComputerUseActivity } from './computerUse';

const idleSession = {
  id: 'pane-1',
  workspaceId: 'ws-1',
  kind: 'claude',
  title: 'Work',
  status: 'idle',
  logs: [],
} as unknown as RunSession;

function permissionCard(id: string, headline: string, command: string): Card {
  return {
    kind: 'permission',
    requestId: id,
    title: 'Allow tool?',
    tool: 'Bash',
    headline,
    fields: [{ label: 'Command', value: command, code: true }],
    canAllow: true,
    inputJson: JSON.stringify({ command }),
    rawJson: 'JSON',
    onceOnly: 'Once only',
    deny: 'Deny',
    allowOnce: 'Allow once',
  } as Card;
}

describe('v0.7.1 desktop computer-use UX', () => {
  it('prioritizes higher-risk screen-hand permission cards over browser-hand cards', () => {
    const browserCard = permissionCard('req-1', 'agent-browser · open (localhost:4100)', 'agent-browser open http://localhost:4100');
    const screenCard = permissionCard('req-2', 'cua-driver · click (Safari)', 'cua-driver click --app Safari');

    const activity = detectComputerUseActivity(idleSession, [browserCard, screenCard]);
    expect(activity).toEqual({
      role: 'screen',
      tool: 'cua-driver',
      summary: 'cua-driver · click (Safari)',
      waiting: true,
    });
  });

  it('strips Unicode bidi overrides and control characters from the pane header summary', () => {
    const spoofed = permissionCard(
      'req-3',
      'cua-driver · click (\u202EirafaS\u202C\u0007\nSecond line)',
      'cua-driver click Safari',
    );
    const activity = detectComputerUseActivity(idleSession, [spoofed]);
    expect(activity?.role).toBe('screen');
    expect(activity?.summary).not.toMatch(/[\u202E\u202C\u0007\n]/);
    expect(activity?.summary).toContain('cua-driver · click');
  });
});
