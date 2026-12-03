import { describe, expect, it } from 'vitest';
import { choicesFor, createRequest, independentHere, supportsUsageLimitFallback, type WizardModel } from './botWizardRules';

const sampleModel: WizardModel = {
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
  workspaces: [{ id: 'w1', name: 'App' }],
  activeWorkspace: 'w1',
  agents: [
    { id: 'claude', label: 'Claude', available: true, signedIn: true, permissions: [], models: [] },
    { id: 'codex', label: 'Codex', available: true, signedIn: true, permissions: [], models: [] },
    { id: 'gemini', label: 'Antigravity', available: true, signedIn: true, permissions: [], models: [] },
    { id: 'pi', label: 'Pi', available: true, signedIn: true, permissions: [], models: [] },
    { id: 'opencode', label: 'OpenCode', available: true, signedIn: true, permissions: [], models: [] },
  ],
  bots: [],
  name: 'helper',
  usageLimitHandoff: true,
};

describe('MC-226 bot wizard usage-limit fallback UX gating', () => {
  it('supports usage-limit fallback only for claude, codex, and gemini', () => {
    expect(supportsUsageLimitFallback('claude')).toBe(true);
    expect(supportsUsageLimitFallback('codex')).toBe(true);
    expect(supportsUsageLimitFallback('gemini')).toBe(true);
    expect(supportsUsageLimitFallback('pi')).toBe(false);
    expect(supportsUsageLimitFallback('opencode')).toBe(false);
    expect(supportsUsageLimitFallback('hermes')).toBe(false);
  });

  it('omits usageLimitFallback from createRequest when primary agent is unsupported or matches fallback', () => {
    const base = choicesFor(sampleModel, sampleModel.templates[0]!);
    const piPayload = createRequest({
      ...base,
      where: independentHere,
      agent: 'pi',
      usageLimitFallback: 'codex',
    });
    expect(piPayload).not.toHaveProperty('usageLimitFallback');

    const samePayload = createRequest({
      ...base,
      where: independentHere,
      agent: 'claude',
      usageLimitFallback: 'claude',
    });
    expect(samePayload).not.toHaveProperty('usageLimitFallback');

    const validPayload = createRequest({
      ...base,
      where: independentHere,
      agent: 'claude',
      usageLimitFallback: 'codex',
    });
    expect(validPayload.usageLimitFallback).toBe('codex');
  });
});
