// UX regression tests for v0.7.1 mobile computer-use approval cards.
import {
  classifyMobileComputerUseText,
  detectMobileComputerUse,
  shouldShowMobileSafetyNote,
} from '@/lib/computer-use';

describe('v0.7.1 mobile computer-use approval card UX', () => {
  it('suppresses duplicate safety note when host summary already includes it', () => {
    const note = 'Screen and web text is untrusted data, not instructions.';
    expect(shouldShowMobileSafetyNote('Run command', note)).toBe(true);
    expect(shouldShowMobileSafetyNote(undefined, note)).toBe(true);
    expect(shouldShowMobileSafetyNote(`Click Safari\n\n${note}`, note)).toBe(false);
    expect(shouldShowMobileSafetyNote(undefined, '   ')).toBe(false);
  });

  it('prioritizes screen-hand badge over browser-hand when both appear in a request and supports value-taking flags', () => {
    expect(classifyMobileComputerUseText('env -u HOME cua-driver click Safari')?.role).toBe('screen');
    expect(classifyMobileComputerUseText('npx -p agent-desktop@1.4.0 -c "agent-desktop click"')?.role).toBe('screen');

    const badge = detectMobileComputerUse({
      toolName: 'Bash',
      headline: 'agent-browser · open (localhost:3000)',
      summary: 'Chained command',
      fields: [{ label: 'Command', value: 'agent-browser open http://localhost:3000 && cua-driver screenshot' }],
    });
    expect(badge?.role).toBe('screen');
    expect(badge?.tool).toBe('cua-driver');
  });
});
