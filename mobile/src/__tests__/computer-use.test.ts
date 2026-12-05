import { classifyMobileComputerUseText, detectMobileComputerUse } from '@/lib/computer-use';

describe('mobile computer-use approval badge detection (v0.7.1)', () => {
  it('detects screen-hand and browser-hand requests including wrapped and obfuscated invocations', () => {
    expect(classifyMobileComputerUseText('cua-driver · click (Safari)')).toEqual({
      role: 'screen',
      tool: 'cua-driver',
      roleKey: 'computerUse.role.screen',
      safetyNoteKey: 'computerUse.approval.safetyNote',
    });
    expect(classifyMobileComputerUseText('env FOO=1 cua\u200B-driver screenshot')).toEqual({
      role: 'screen',
      tool: 'cua-driver',
      roleKey: 'computerUse.role.screen',
      safetyNoteKey: 'computerUse.approval.safetyNote',
    });
    expect(classifyMobileComputerUseText('npx @playwright/cli@0.1.25 open http://localhost:4100')).toEqual({
      role: 'browser',
      tool: 'playwright-cli',
      roleKey: 'computerUse.role.browser',
      safetyNoteKey: 'computerUse.approval.safetyNote',
    });
    expect(classifyMobileComputerUseText('npx agent-browser@latest open http://localhost:4100')).toEqual({
      role: 'browser',
      tool: 'agent-browser',
      roleKey: 'computerUse.role.browser',
      safetyNoteKey: 'computerUse.approval.safetyNote',
    });
    expect(classifyMobileComputerUseText('npx agent-desktop@1.4.0-beta.1 snapshot')).toEqual({
      role: 'screen',
      tool: 'agent-desktop',
      roleKey: 'computerUse.role.screen',
      safetyNoteKey: 'computerUse.approval.safetyNote',
    });
  });

  it('ignores non-computer-use coding tool calls and benign mentions', () => {
    expect(
      detectMobileComputerUse({
        toolName: 'Bash',
        headline: 'Run unit tests',
        summary: 'npm test',
        fields: [{ label: 'Command', value: 'git commit -m "mention cua-driver"' }],
      }),
    ).toBeNull();
  });

  it('surfaces screen role and data-not-instructions safety note on computer-use approval cards', () => {
    const badge = detectMobileComputerUse({
      toolName: 'Bash',
      headline: undefined,
      summary: 'Command execution',
      fields: [{ label: 'Command', value: 'agent-browser open http://localhost:3000' }],
    });
    expect(badge).toEqual({
      role: 'browser',
      tool: 'agent-browser',
      roleKey: 'computerUse.role.browser',
      safetyNoteKey: 'computerUse.approval.safetyNote',
    });
  });
});
