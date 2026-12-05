// Performance & prefilter soundness tests for desktop pane computer-use activity detection.
import { describe, expect, it } from 'vitest';
import { classifyComputerUseText } from './computerUse';

describe('v0.7.1 desktop computer-use prefilter performance & soundness', () => {
  it('still catches obfuscated and whitespace-padded computer-use commands', () => {
    expect(classifyComputerUseText('   c\u200Bua-driver click Safari')).toEqual({
      role: 'screen',
      tool: 'cua-driver',
    });
    expect(classifyComputerUseText(' '.repeat(5000) + 'agent-browser open http://localhost:4100')).toEqual({
      role: 'browser',
      tool: 'agent-browser',
    });
  });

  it('fast-paths high-volume benign streaming tool logs without overhead', () => {
    const samples = [
      'Read native/windows/web/src/pane/PaneView.tsx',
      'cargo test -p mighty-delegation --lib',
      'git diff --stat main',
      'Edit native/tauri/src-tauri/src/loops.rs',
      'npm run typecheck && npm test',
    ];
    for (const s of samples) expect(classifyComputerUseText(s)).toBeNull();
    // Time only the classifier: 50,000 `expect` calls inside the loop cost more than the work measured and pushed slower CI runners
    // over the budget.
    let matches = 0;
    const t0 = performance.now();
    for (let i = 0; i < 10_000; i++) {
      for (const s of samples) {
        if (classifyComputerUseText(s) !== null) matches++;
      }
    }
    const elapsedMs = performance.now() - t0;
    expect(matches).toBe(0);
    expect(elapsedMs).toBeLessThan(500);
  });
});
