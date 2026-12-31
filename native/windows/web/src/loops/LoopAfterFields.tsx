// The start sheet's choices for after the criteria pass: the judge, better ways and improvement rounds. The web client draws them too.
import { useServices } from '../app/context';
import { VoiceFieldMic } from '../composer/VoiceInput';
import { insertDictatedText } from '../composer/voiceModel';
import type { WizardModel } from '../shell/botWizardRules';
import {
  autoJudge, judgeName, lensWords, loopJudges, loopLenses, MAXIMUM_IMPROVE_ROUNDS, RUBRIC_CHARS, toggleLens, type LoopAfter,
} from './model';

/** MC-137, MC-138, MC-573: who looks at the work besides the agent that does it, whether they propose better ways, and what happens once
 *  the criteria pass. `agents`: this computer's, to say which one 자동 asks (absent: another computer's loop, whose agents are not known here). */
export function LoopAfterFields({ after, busy, onChange, agents, working = '', proposes = true }: {
  after: LoopAfter;
  busy: boolean;
  onChange: (after: LoopAfter) => void;
  agents?: WizardModel['agents'];
  working?: string;
  proposes?: boolean;
}) {
  const { t } = useServices();
  const propose = after.propose ?? 'off';
  const nameOf = (id: string) => agents?.find((a) => a.id === id)?.label ?? judgeName(id);
  const first = agents ? autoJudge(agents, working) : null;
  const judgeWords = (id: string) => {
    const known = agents?.find((a) => a.id === id);
    if (known?.available === false) return t('loop.ui.create.judgeNotInstalled', { agent: nameOf(id) });
    return id === working ? t('loop.ui.create.judgeWorking', { agent: nameOf(id) }) : nameOf(id);
  };
  return (
    <>
      <div className="loop-create-field" data-testid="loop-create-review">
        <span className="loop-create-label">{t('loop.ui.create.review')}</span>
        <div className="loop-create-limits">
          <label className="loop-create-limit">
            <span>{t('loop.ui.create.judge')}</span>
            <select
              className="dialog-field"
              data-testid="loop-create-judge"
              value={after.judge}
              disabled={busy}
              onChange={(event) => onChange({ ...after, judge: event.target.value })}
            >
              <option value="auto">
                {first === null ? t('loop.ui.create.judgeAuto')
                  : t(first === working ? 'loop.ui.create.judgeAutoSame' : 'loop.ui.create.judgeAutoNamed', { agent: nameOf(first) })}
              </option>
              {loopJudges.map((j) => (
                <option key={j.id} value={j.id} disabled={agents?.find((a) => a.id === j.id)?.available === false}>{judgeWords(j.id)}</option>
              ))}
              <option value="off">{t('loop.ui.create.judgeOff')}</option>
            </select>
          </label>
          {proposes && (
            <label className="loop-create-limit">
              <span>{t('loop.ui.create.propose')}</span>
              <select
                className="dialog-field"
                data-testid="loop-create-propose"
                value={propose}
                disabled={busy}
                onChange={(event) => onChange({ ...after, propose: event.target.value as LoopAfter['propose'] })}
              >
                <option value="ask">{t('loop.ui.create.proposeAsk')}</option>
                <option value="auto">{t('loop.ui.create.proposeAuto')}</option>
                <option value="off">{t('loop.ui.create.proposeOff')}</option>
              </select>
            </label>
          )}
        </div>
        {proposes && propose !== 'off' && <p className="loop-create-hint" data-testid="loop-create-propose-note">{t('loop.ui.create.proposeNote')}</p>}
        {after.judge !== 'off' && <p className="loop-create-hint" data-testid="loop-create-judge-note">{t('loop.ui.create.judgeNote')}</p>}
        {after.judge !== 'off' && (
          <>
            <div className="loop-create-label-row">
              <label className="loop-create-after-title" htmlFor="loop-create-rubric">{t('loop.ui.create.rubric')}</label>
              <VoiceFieldMic
                fieldId="loop-rubric"
                disabled={busy}
                testId="loop-rubric-mic"
                onDictated={(spoken) => onChange({ ...after, rubric: insertDictatedText(after.rubric ?? '', spoken, null, null, RUBRIC_CHARS).text })}
              />
            </div>
            <textarea
              id="loop-create-rubric"
              className="loop-create-textarea"
              data-testid="loop-create-rubric"
              value={after.rubric ?? ''}
              maxLength={RUBRIC_CHARS}
              placeholder={t('loop.ui.create.rubricPlaceholder')}
              disabled={busy}
              onChange={(event) => onChange({ ...after, rubric: event.target.value })}
            />
            <p className="loop-create-hint">{t('loop.ui.create.rubricNote')}</p>
          </>
        )}
      </div>
      <div className="loop-create-field" data-testid="loop-create-after">
        <span className="loop-create-label">{t('loop.ui.create.after')}</span>
        <div className="loop-create-lenses" role="group" aria-label={t('loop.ui.create.improve')}>
          <span className="loop-create-after-title">{t('loop.ui.create.improve')}</span>
          {loopLenses.map((lens) => (
            <label key={lens} className="loop-create-lens">
              <input
                type="checkbox"
                data-testid={'loop-create-lens-' + lens}
                checked={after.lenses.includes(lens)}
                disabled={busy || after.rounds === 0}
                onChange={() => onChange(toggleLens(after, lens))}
              />
              <span>{lensWords(lens, t)}</span>
            </label>
          ))}
        </div>
        <div className="loop-create-limits">
          <label className="loop-create-limit">
            <span>{t('loop.ui.create.improveRounds')}</span>
            <select
              className="dialog-field"
              data-testid="loop-create-improve-rounds"
              value={String(after.rounds)}
              disabled={busy}
              onChange={(event) => onChange({ ...after, rounds: Number(event.target.value) })}
            >
              <option value="0">{t('loop.ui.create.improveOff')}</option>
              {Array.from({ length: MAXIMUM_IMPROVE_ROUNDS }, (_, i) => i + 1).map((n) => (
                <option key={n} value={String(n)}>{t('loop.ui.create.improveRoundsOption', { n })}</option>
              ))}
            </select>
          </label>
        </div>
        {after.rounds > 0 && after.lenses.length > 0 && <p className="loop-create-hint">{t('loop.ui.create.improveNote')}</p>}
      </div>
    </>
  );
}
