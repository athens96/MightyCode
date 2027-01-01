import { useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { useServices, useStoreSelector } from '../app/context';
import { DialogShell } from '../dialogs/DialogShell';
import { Icon } from '../icons/Icon';
import { activeSessionId } from '../store/store';
import { usePageOverlay } from '../shell/overlay';
import { DesignPreview, DesignTools, type Target } from './DesignPreview';
import { maximumDraft } from './keys';
import './draftWorkbench.css';

type Mode = 'studio' | 'sequence';
interface Plan {
  steps: { id: number; text: string }[];
  scope: string;
}
interface Props {
  target: Target;
  draft: string;
  blocked: boolean;
  apply: (text: string) => void;
}

export function DraftWorkbench({ draft, blocked, target, apply }: Props) {
  const { t } = useServices();
  const [mode, setMode] = useState<Mode | null>(null);
  const [last, setLast] = useState<{ draft: string; source: string; plan: Plan } | null>(null);
  const previous = mode === 'sequence' && last?.draft === draft ? last : null;
  return <div className="wb-entry">
    {(['studio', 'sequence'] as const).map(key => <button type="button" key={key} className="composer-menu-button"
      disabled={blocked} aria-haspopup="dialog" onClick={() => setMode(key)}>
      <Icon name={key === 'studio' ? 'sparkles' : 'list-todo'} size={14} />{t('composer.' + key + '.title')}
    </button>)}
    {mode && <WorkbenchDialog mode={mode} target={target} source={previous?.source ?? draft}
      existing={previous?.plan} blocked={blocked} draft={draft} close={() => setMode(null)}
      apply={(text, plan) => {
        if (plan) setLast({ draft: text, source: previous?.source ?? draft, plan });
        setMode(null);
        apply(text);
      }} />}
  </div>;
}

function WorkbenchDialog({ mode, target, source, existing, draft, blocked, apply, close }: Omit<Props, 'apply'> & {
  mode: Mode; source: string; existing?: Plan; close: () => void; apply: (text: string, plan?: Plan) => void;
}) {
  const { t, store } = useServices();
  usePageOverlay(true);
  const active = useStoreSelector(activeSessionId);
  const fill = useStoreSelector(state => state.fills[target.paneId]?.seq);
  const [opening] = useState(() => ({ draft, source, active, fill, target }));
  const [parts] = useState(() => {
    const lines = opening.source.split(/(?:[\n,，、;；。]+|\.\s+| (?:and|then) )/i)
      .map(line => line.trim()).filter(Boolean);
    // Keep every clause without mounting thousands of fields for a pasted document.
    return lines.length > 12 ? [...lines.slice(0, 11), lines.slice(11).join('\n')] : lines;
  });
  const [plan, setPlan] = useState<Plan>(() => {
    const steps = parts.map((text, id) => ({ id, text }));
    if (steps.length < 2) steps.push({ id: steps.length, text: t('composer.sequence.related') });
    return existing ?? { steps, scope: t('composer.sequence.defaultScope') };
  });
  const nextId = useRef(plan.steps.reduce((max, step) => Math.max(max, step.id + 1), 0));
  const [review, setReview] = useState(false);
  const [composing, setComposing] = useState(false);
  const [widget, setWidget] = useState(() => [t('composer.studio.quotaLabel'), t('composer.studio.jobs'), 'remote tasks', 'quota']
    .some(term => opening.source.toLowerCase().includes(term.toLowerCase())));
  const [layout, setLayout] = useState(0);
  const [light, setLight] = useState(() => document.documentElement.dataset.theme === 'light');
  const [tool, setTool] = useState('');
  const studio = mode === 'studio';
  const title = t('composer.' + mode + '.title');
  const choices = (widget ? ['balanced', 'quota', 'tasks'] : ['cards', 'focus', 'list']).map(key => ({
    name: t('composer.studio.' + key), detail: t('composer.studio.' + key + 'Parts'),
  }));
  const choice = choices[layout]!;
  const topics = parts.slice(0, 3).map(text => {
    const chars = Array.from(text.slice(0, 98));
    return chars.length > 48 ? chars.slice(0, 48).join('') + '…' : text;
  });
  if (topics.length < 2) topics.push(t('composer.studio.details'));
  const start = t('composer.sequence.start');
  const finish = t('composer.sequence.finish');
  const scope = t('composer.sequence.scope');
  const design = [choice.name, t(light ? 'composer.studio.light' : 'composer.studio.dark'), choice.detail,
    widget ? t('composer.studio.widget') : topics.join(' / ')].join(' · ');
  const addition = studio
    ? t('composer.studio.reuse') + '\n' + design + (tool ? '\n' + t('composer.studio.use', { tool }) : '')
    : [title, ...[start, ...plan.steps.map(step => step.text), finish].map((text, i) => (i + 1) + '. ' + text), scope + ' · ' + plan.scope].join('\n');
  const result = opening.source + '\n\n' + addition;
  const conflict = blocked || opening.draft !== draft || opening.active !== active || opening.fill !== fill ||
    opening.target.paneId !== target.paneId || opening.target.provider !== target.provider || opening.target.workspaceId !== target.workspaceId;
  const error = conflict ? t('composer.studio.changed') : result.length > maximumDraft ? t('composer.studio.limit') : '';
  const invalid = !studio && (!plan.scope.trim() || plan.steps.some(step => !step.text.trim()));
  const move = (index: number, offset: number) => {
    const steps = [...plan.steps];
    steps.splice(index + offset, 0, ...steps.splice(index, 1));
    setPlan({ ...plan, steps });
  };
  const lock = (number: number, text: string) => <div className="wb-step">
    <b>{number}</b><strong>{text}</strong><small>{t('composer.sequence.lock')}</small>
  </div>;
  return createPortal(<DialogShell kind="panel" panel={mode} width={800} height={560} minWidth={310}
    title={title} label={title} subtitle={t('composer.studio.hint')} onCancel={close} focus="frame"
    icon={<Icon name={studio ? 'sparkles' : 'list-todo'} size={18} />}
    backdrop={{ 'data-page-overlay': '', onCompositionStart: () => setComposing(true), onCompositionEnd: () => setComposing(false) }}
    bodyClassName="wb-body" className="wb-dialog"
    buttons={<>
      <button type="button" className="btn" onClick={close}>{t('common.cancel')}</button>
      {review && <button type="button" className="btn" onClick={() => setReview(false)}>{t('composer.sequence.edit')}</button>}
      <button type="button" className="btn primary" disabled={composing || invalid || !!error}
        onClick={() => {
          const state = store.getState();
          if (activeSessionId(state) !== opening.active || state.fills[target.paneId]?.seq !== opening.fill) return;
          if (studio || review) apply(result, studio ? undefined : plan);
          else setReview(true);
        }}>
        {t(studio || review ? 'composer.studio.apply' : 'composer.sequence.review')}
      </button>
    </>}>
    <div className="wb-stack">
      <div className="wb-request">{opening.source}</div>
      {error && <div className="composer-error" role="alert">{error}</div>}
      {studio ? <>
        <div className="wb-flex">
          <div className="computer-options">
            {['screen', 'widget'].map((key, i) => <button key={key} type="button" aria-pressed={widget === !!i}
              onClick={() => setWidget(!!i)}>{t('composer.studio.' + key)}</button>)}
          </div>
          <div className="computer-options">
            {['dark', 'light'].map((key, i) => <button key={key} type="button" aria-pressed={light === !!i}
              onClick={() => setLight(!!i)}>{t('composer.studio.' + key)}</button>)}
          </div>
        </div>
        <div className="wb-columns">
          <DesignPreview widget={widget} layout={layout} light={light} topics={topics} />
          <div className="wb-stack">
            {choices.map(({ name, detail }, i) => <button type="button" key={name} className="wb-choice"
              aria-pressed={i === layout} onClick={() => setLayout(i)}>
              <strong>{name}</strong><small>{detail}</small>
            </button>)}
          </div>
        </div>
        <small>{t('composer.studio.reuse')} {design}</small>
        <DesignTools target={target} selected={tool} select={setTool} close={close} />
        {tool && <small>{t('composer.studio.use', { tool })}</small>}
      </> : <div className="wb-columns">
        <div className="wb-stack">
          {lock(1, start)}
          {plan.steps.map(({ id, text }, i) => <div key={id} className="wb-step">
            <b>{i + 2}</b>
            {review ? <span>{text}</span> : <>
              <textarea rows={2} aria-label={t('composer.sequence.step', { number: i + 2 })} value={text}
                onChange={event => setPlan({ ...plan, steps: plan.steps.map(step => step.id === id ? { id, text: event.target.value } : step) })} />
              <div>
                <button type="button" aria-label={t('queue.moveUp')} disabled={!i} onClick={() => move(i, -1)}>↑</button>
                <button type="button" aria-label={t('queue.moveDown')} disabled={i === plan.steps.length - 1} onClick={() => move(i, 1)}>↓</button>
                <button type="button" aria-label={t('composer.sequence.remove')} disabled={plan.steps.length === 1}
                  onClick={() => setPlan({ ...plan, steps: plan.steps.filter(step => step.id !== id) })}>×</button>
              </div>
            </>}
          </div>)}
          {!review && <button type="button" className="btn" onClick={() =>
            setPlan({ ...plan, steps: [...plan.steps, { id: nextId.current++, text: '' }] })}>{t('composer.sequence.add')}</button>}
          {lock(plan.steps.length + 2, finish)}
        </div>
        <div className="wb-stack wb-scope">
          <strong>{scope}</strong>
          {review ? <span>{plan.scope}</span> : <textarea rows={6} aria-label={scope} value={plan.scope}
            onChange={event => setPlan({ ...plan, scope: event.target.value })} />}
        </div>
      </div>}
    </div>
  </DialogShell>, document.body);
}
