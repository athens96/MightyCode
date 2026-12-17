import { parseBots, runWord } from '@/lib/bots';
import { t } from '@/lib/i18n';

/** MC-442: the phone names a bot's recent run as the desktop bot home does. */
describe('bot run phase (MC-442)', () => {
  const home = (recent: unknown[]) => parseBots({ bots: [{ id: 'p', handle: 'a', home: { recent } }] }).bots[0]!.home!.recent;

  it('reads the phase the host sends and drops one it does not know', () => {
    const runs = home([
      { name: 'A', state: 'running', word: '진행 중', at: '2026-12-17T01:00:00Z', times: 1, phase: 'waitingTurn' },
      { name: 'B', state: 'skipped', word: '건너뜀', at: '2026-12-17T00:00:00Z', times: 1, phase: 'startFailed' },
      { name: 'C', state: 'done', word: '완료', at: '2026-12-16T00:00:00Z', times: 1, phase: 'someday' },
    ]);
    expect(runs.map((run) => run.phase)).toEqual(['waitingTurn', 'startFailed', undefined]);
  });

  it('says the phase in the desktop words, and an older host keeps its own word', () => {
    const [queued, older] = home([
      { name: 'A', state: 'running', word: '진행 중', at: '2026-12-17T01:00:00Z', times: 2, phase: 'waitingTurn' },
      { name: 'B', state: 'done', word: '완료', at: '2026-12-17T00:00:00Z', times: 1 },
    ]);
    expect(runWord(queued!, t)).toBe(`${t('botHome.phase.waitingTurn')} ×2`);
    expect(runWord(queued!, t)).not.toBe('botHome.phase.waitingTurn ×2');
    expect(runWord(older!, t)).toBe('완료');
  });
});
