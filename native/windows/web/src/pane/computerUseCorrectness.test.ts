// Correctness regression tests for v0.7.1 desktop pane computer-use classifier edge cases.
import { describe, expect, it } from 'vitest';
import { classifyComputerUseText } from './computerUse';

describe('v0.7.1 desktop computer-use classifier edge cases', () => {
  it('handles value-taking env/npx flags and split-string wrappers without hiding active screen-hand commands', () => {
    expect(classifyComputerUseText('env -u HOME cua-driver click Safari')).toEqual({
      role: 'screen',
      tool: 'cua-driver',
    });
    expect(classifyComputerUseText('env -C /tmp cua-driver screenshot')).toEqual({
      role: 'screen',
      tool: 'cua-driver',
    });
    expect(classifyComputerUseText('env -S "cua-driver click Safari"')).toEqual({
      role: 'screen',
      tool: 'cua-driver',
    });
    expect(classifyComputerUseText('npx -p agent-desktop@1.4.0 -c "agent-desktop click Safari"')).toEqual({
      role: 'screen',
      tool: 'agent-desktop',
    });
  });

  it('strips npm dist-tags and prerelease versions on both scoped and unscoped computer-use packages', () => {
    expect(classifyComputerUseText('npx agent-browser@latest open http://localhost:3000')).toEqual({
      role: 'browser',
      tool: 'agent-browser',
    });
    expect(classifyComputerUseText('npx agent-desktop@1.4.0-beta.1 snapshot')).toEqual({
      role: 'screen',
      tool: 'agent-desktop',
    });
    expect(classifyComputerUseText('npx @playwright/cli@next open http://localhost:3000')).toEqual({
      role: 'browser',
      tool: 'playwright-cli',
    });
  });
});
