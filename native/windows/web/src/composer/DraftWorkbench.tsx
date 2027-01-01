import { useEffect, useRef, useState, type DragEvent } from 'react';
import { createPortal } from 'react-dom';
import { useServices, useStoreSelector } from '../app/context';
import { DialogShell } from '../dialogs/DialogShell';
import { Icon } from '../icons/Icon';
import { activeSessionId } from '../store/store';
import { usePageOverlay } from '../shell/overlay';
import { useComposition } from './composition';
import { DesignPreview, DesignTools, type Target } from './DesignPreview';
import { maximumDraft } from './keys';
import { draftText, recall, remember, type Mode, type Plan, type Selection } from './workbenchDraft';
import './draftWorkbench.css';

function blockFiles(event: DragEvent) {
  event.stopPropagation();
  if (event.dataTransfer.types.includes('Files') || event.dataTransfer.files.length) event.preventDefault();
}

const icons = { studio: 'sparkles', sequence: 'clipboard-list' } as const satisfies Record<Mode, string>;

/** Where one clause of a request ends. A comma or full stop right between two digits is the number's own (1,000), never an end. */
const clauseEnd = /(?:[\n、;；]|(?<!\p{Nd})[,，。]|[,，。](?!\p{Nd}))+|\.\s+| (?:and|then) /iu;

interface Props {
  target: Target;
  draft: string;
  blocked: boolean;
  /** The last syllable is still being composed in the editor. */
  composing: boolean;
  endComposition: () => void;
  apply: (text: string) => void;
}

/** Two of the toolbar's pills. They keep their place while the draft is empty, so the first letter never moves the editor (MC-631). */
export function DraftWorkbench({ draft, blocked, composing, endComposition, target, apply }: Props) {
  const { t, store } = useServices();
  const [mode, setMode] = useState<Mode | null>(null);
  const empty = !draft.trim();
  // A composition never turns the buttons off (the press that ends it would be lost): the dialog waits for its end, and then
  // opens with the whole text.
  const [asked, setAsked] = useState<Mode | null>(null);
  useEffect(() => {
    if (!asked || composing) return;
    setAsked(null);
    if (!blocked && !empty) setMode(asked);
  }, [asked, composing, blocked, empty]);
  const open = (next: Mode) => {
    if (composing) endComposition();
    setAsked(next);
  };
  // The dialog works on the draft it opened with: one emptied from outside closes it.
  useEffect(() => { if (empty) setMode(null); }, [empty]);
  return <span className="wb-entry">
    {(['studio', 'sequence'] as const).map(key => {
      const name = t('composer.' + key + '.title');
      const tip = empty ? t('composer.workbench.empty', { name }) : name;
      const off = blocked || empty;
      // A disabled button takes no pointer, so the words around it are what the pointer finds.
      return <span key={key} className="wb-entry-slot" title={off ? tip : undefined}>
        <button type="button" className="composer-pill compact" data-testid={'composer-' + key} aria-label={name} title={tip}
          disabled={off} aria-haspopup="dialog" onClick={() => open(key)}>
          <Icon name={icons[key]} size={14} weight={1.75} /><span className="wb-entry-name">{name}</span>
        </button>
      </span>;
    })}
    {mode && <WorkbenchDialog mode={mode} target={target} blocked={blocked || composing} draft={draft} close={() => setMode(null)}
      apply={selection => {
        remember(store, target, selection);
        setMode(null);
        apply(draftText(selection));
      }} />}
  </span>;
}

function WorkbenchDialog({ mode, target, draft, blocked, apply, close }: Pick<Props, 'target' | 'draft' | 'blocked'> & {
  mode: Mode; close: () => void; apply: (selection: Selection) => void;
}) {
  const { t, store } = useServices();
  usePageOverlay(true);
  const active = useStoreSelector(activeSessionId);
  const fill = useStoreSelector(state => state.fills[target.paneId]?.seq);
  const [opening] = useState(() => ({ draft, active, fill, target, saved: recall(store, target, draft) }));
  const { saved } = opening;
  const previous = saved.studio;
  const [parts] = useState(() => {
    const lines = saved.source.split(clauseEnd)
      .map(line => line.trim()).filter(Boolean);
    // Keep every clause without mounting thousands of fields for a pasted document.
    return lines.length > 12 ? [...lines.slice(0, 11), lines.slice(11).join('\n')] : lines;
  });
  const [plan, setPlan] = useState<Plan>(() => {
    const steps = parts.map((text, id) => ({ id, text }));
    if (steps.length < 2) steps.push({ id: steps.length, text: t('composer.sequence.related') });
    return saved.sequence ?? { steps, scope: t('composer.sequence.defaultScope') };
  });
  const nextId = useRef(plan.steps.reduce((max, step) => Math.max(max, step.id + 1), 0));
  const [review, setReview] = useState(false);
  const { composing, handlers: composition } = useComposition();
  const [widget, setWidget] = useState(() => previous?.widget ?? [
    t('composer.studio.quotaLabel'), t('composer.studio.jobs'), ...t('composer.studio.keywords').split(','),
    'remote tasks', 'quota', 'widget',
  ].some(term => term.trim() && saved.source.toLowerCase().includes(term.trim().toLowerCase())));
  const [layout, setLayout] = useState(previous?.layout ?? 0);
  const [light, setLight] = useState(() => previous?.light ?? document.documentElement.dataset.theme === 'light');
  const [tool, setTool] = useState(previous?.tool ?? '');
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
  const selected: Selection = studio
    ? { ...saved, studio: { widget, layout, light, tool, text: addition } }
    : { ...saved, sequence: { ...plan, text: addition } };
  const result = draftText(selected);
  const conflict = blocked || opening.draft !== draft || opening.active !== active || opening.fill !== fill ||
    opening.target.paneId !== target.paneId || opening.target.provider !== target.provider || opening.target.workspaceId !== target.workspaceId;
  const error = conflict ? t('composer.studio.changed') : result.length > maximumDraft ? t('composer.studio.limit') : '';
  const commit = (selection: Selection) => {
    const state = store.getState();
    if (conflict || composing || activeSessionId(state) !== opening.active || state.fills[target.paneId]?.seq !== opening.fill) return;
    apply(selection);
  };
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
    icon={<Icon name={icons[mode]} size={18} />}
    onKeyDown={event => event.stopPropagation()}
    backdrop={{
      'data-page-overlay': '', ...composition,
      onDragEnter: blockFiles, onDragOver: blockFiles, onDragLeave: blockFiles, onDrop: blockFiles,
      onPaste: (event: React.ClipboardEvent) => {
        event.stopPropagation();
        if (event.clipboardData.files.length) event.preventDefault();
      },
    }}
    bodyClassName="wb-body" className="wb-dialog"
    buttons={<>
      {saved[mode] && <button type="button" className="btn" disabled={conflict || composing}
        onClick={() => commit({ ...saved, [mode]: undefined })}>{t(studio ? 'composer.studio.detach' : 'composer.sequence.detach')}</button>}
      <button type="button" className="btn" onClick={close}>{t('common.cancel')}</button>
      {review && <button type="button" className="btn" onClick={() => setReview(false)}>{t('composer.sequence.edit')}</button>}
      <button type="button" className="btn primary" disabled={composing || invalid || !!error}
        onClick={() => {
          if (studio || review) commit(selected);
          else setReview(true);
        }}>
        {t(studio || review ? 'composer.studio.apply' : 'composer.sequence.review')}
      </button>
    </>}>
    <div className="wb-stack">
      <div className="wb-request">{saved.source}</div>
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
              <Icon name={i === 0 ? 'columns-2' : i === 1 ? 'layers' : 'list-todo'} size={22} />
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
