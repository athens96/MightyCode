import { describe, expect, it } from 'vitest';
import { buildLoopFallbackOptions, supportsLoopUsageLimitFallback } from './model';

describe('MC-227 loop usage-limit fallback UX rules', () => {
  it('only enables fallback UI for providers that support usage-limit continuation', () => {
    expect(supportsLoopUsageLimitFallback('claude')).toBe(true);
    expect(supportsLoopUsageLimitFallback('codex')).toBe(true);
    expect(supportsLoopUsageLimitFallback('gemini')).toBe(true);
    expect(supportsLoopUsageLimitFallback('pi')).toBe(false);
    expect(supportsLoopUsageLimitFallback('opencode')).toBe(false);
    expect(supportsLoopUsageLimitFallback('hermes')).toBe(false);
    expect(supportsLoopUsageLimitFallback('')).toBe(false);
    expect(supportsLoopUsageLimitFallback(null)).toBe(false);
  });

  it('retains a saved explicit fallback option even while that agent is temporarily signed out', () => {
    const wizardAgents = [
      { id: 'claude', label: 'Claude', available: true, signedIn: true },
      { id: 'codex', label: 'Codex', available: true, signedIn: false },
      { id: 'gemini', label: 'Antigravity', available: false, signedIn: false },
    ];
    const result = buildLoopFallbackOptions(wizardAgents, 'claude', 'codex');
    // Saved 'codex' stays in the <select> options so the dropdown never silently misdisplays "Auto".
    expect(result.options).toEqual([{ id: 'codex', label: 'Codex' }]);
    // Still flags noneReady so the UI warns that no other signed-in agent can currently take over.
    expect(result.noneReady).toBe(true);
  });

  it('lists other ready signed-in agents and clears noneReady when at least one is ready', () => {
    const wizardAgents = [
      { id: 'claude', label: 'Claude', available: true, signedIn: true },
      { id: 'codex', label: 'Codex', available: true, signedIn: true },
      { id: 'gemini', label: 'Antigravity', available: true, signedIn: false },
      { id: 'pi', label: 'Pi', available: true, signedIn: true },
    ];
    const result = buildLoopFallbackOptions(wizardAgents, 'claude', 'auto');
    expect(result.options).toEqual([{ id: 'codex', label: 'Codex' }]);
    expect(result.noneReady).toBe(false);
  });
});
