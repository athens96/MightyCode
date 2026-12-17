import { describe, expect, it } from 'vitest';
import { rerunConfirmArgs } from './reportRules';

// MC-441: the yes to a 다시 실행 preview carries the version of the job the preview showed, so the host refuses a job changed while
// the check was open instead of running what the person did not see.
describe('rerunConfirmArgs', () => {
  it('sends the version the preview showed with the yes', () => {
    expect(rerunConfirmArgs({ id: 'r1' }, { version: 'a1b2c3' })).toEqual({ id: 'r1', version: 'a1b2c3' });
    expect(rerunConfirmArgs({ paneId: 'p', record: 'run-1' }, { version: 'ffee00' })).toEqual({ paneId: 'p', record: 'run-1', version: 'ffee00' });
  });

  it('sends no version when the preview had none (a host too old to give one)', () => {
    expect(rerunConfirmArgs({ id: 'r1' }, {})).toEqual({ id: 'r1' });
    expect(rerunConfirmArgs({ id: 'r1' }, { version: null })).toEqual({ id: 'r1' });
  });
});
