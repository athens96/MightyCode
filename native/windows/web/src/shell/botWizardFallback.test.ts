import { describe, expect, it } from 'vitest';
import { choicesFor, createRequest, independentHere, type WizardModel } from './botWizardRules';

const baseModel: WizardModel = {
  categories: [{ id: 'dev', label: 'Dev' }],
  templates: [
    {
      id: 'blank',
      icon: '🤖',
      category: 'dev',
      label: 'Blank',
      what: 'Custom bot',
      instructions: '',
      needs: 'nothing',
      commandHint: '',
      prompt: '',
      jobs: [],
      examples: [],
      vars: [],
    },
  ],
  workspaces: [{ id: 'ws1', name: 'Repo' }],
  activeWorkspace: 'ws1',
  agents: [
    { id: 'claude', label: 'Claude', available: true, signedIn: true, permissions: [], models: [] },
    { id: 'codex', label: 'Codex', available: true, signedIn: true, permissions: [], models: [] },
  ],
  bots: [],
  name: 'helper',
  usageLimitHandoff: true,
};

describe('MC-226: bot wizard usageLimitFallback payload rules', () => {
  it('omits usageLimitFallback by default or for workspace bots, and includes it for independent bots when set', () => {
    const base = choicesFor(baseModel, baseModel.templates[0]!);
    expect(createRequest(base)).not.toHaveProperty('usageLimitFallback');

    const independentAuto = { ...base, where: independentHere, usageLimitFallback: 'auto' };
    expect(createRequest(independentAuto).usageLimitFallback).toBe('auto');

    const independentCodex = { ...base, where: independentHere, usageLimitFallback: 'codex' };
    expect(createRequest(independentCodex).usageLimitFallback).toBe('codex');

    const independentOff = { ...base, where: independentHere, usageLimitFallback: 'off' };
    expect(createRequest(independentOff)).not.toHaveProperty('usageLimitFallback');

    // Workspace bots must NEVER send usageLimitFallback even if earlier choice held one.
    const workspaceBot = { ...base, where: 'ws1', usageLimitFallback: 'auto' };
    expect(createRequest(workspaceBot)).not.toHaveProperty('usageLimitFallback');
  });
});
