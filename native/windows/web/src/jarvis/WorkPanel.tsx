import { memo, useMemo, useState } from 'react';
import { useServices, useStoreSelector } from '../app/context';
import { ProviderMark } from '../conversation/ProviderMark';
import { Icon } from '../icons/Icon';
import { localClock, type workList, type Scope, type WorkItem } from './work';

const filters = ['working', 'attention', 'recent'] as const;
const pageSize = 24;

const WorkRow = memo(function WorkRow({ item, workspace, open }: {
  item: WorkItem; workspace?: string; open: (id: string) => void;
}) {
  const { t } = useServices();
  const { pane, section, time } = item;
  const label = pane.attention ? t('attention.kind.' + pane.attention.kind) : pane.dashWait || pane.word;
  const caption = workspace || (pane.bot ? t('bot.sidebar.title') : pane.agentLabel);
  const provider = pane.bot ? '@' + pane.bot : pane.agentLabel || t('dashboard.kind.shell');
  const state = section === 'attention' ? 'wait' : pane.tone;
  const date = time > 0 ? new Date(time) : null;
  const when = date && (date.toDateString() === new Date().toDateString()
    ? localClock(date).slice(0, 2).join(':')
    : date.toLocaleDateString(document.documentElement.lang || undefined, { month: 'numeric', day: 'numeric' }));
  return <button type="button" className="j-work" data-tone={state} onClick={() => open(pane.id)}
    title={t('tooltip.dashboard.openPane', { title: pane.title })}>
    <span className="j-work-meta">
      {pane.kind === 'shell' ? <Icon name="square-terminal" size={14} /> :
        <ProviderMark provider={pane.provider} size={14} brand={false} />}
      <span>{[provider, caption !== provider ? caption : ''].filter(Boolean).join(' · ')}</span>
      {date && <time dateTime={date.toISOString()}>{when}</time>}
    </span>
    <strong>{pane.title}</strong>
    <span className="j-work-state"><i />{label}<Icon name="arrow-up-right" size={13} /></span>
  </button>;
});

export const WorkPanel = memo(function WorkPanel({ work, open, notices }: {
  work: ReturnType<typeof workList>; open: (id: string) => void; notices: () => void;
}) {
  const { t } = useServices();
  const workspaces = useStoreSelector(state => state.shell?.workspaces);
  const { items, counts, approvals } = work;
  const names = useMemo(() => new Map(workspaces?.map(w => [w.id, w.name])), [workspaces]);
  const [scope, setScope] = useState<Scope>('all');
  const [limit, setLimit] = useState(pageSize);
  const [query, setQuery] = useState<string | null>(null);
  const needle = query?.trim().toLowerCase();
  const list = items.filter(({ section, pane }) => (scope === 'all' || scope === section)
    && (!needle || [pane.title, names.get(pane.workspaceId), pane.agentLabel, pane.bot]
      .some(field => field?.toLowerCase().includes(needle))));
  const events = approvals > 0 && !needle && (scope === 'all' || scope === 'attention');
  return <section className="j-panel j-work-panel" aria-label={t('jarvis.work')}>
    <h2><Icon name="layers" size={17} />{t('jarvis.work')}
      <button type="button" className="j-icon" title={t('jarvis.search')} aria-label={t('jarvis.search')}
        aria-expanded={query !== null} onClick={() => setQuery(query === null ? '' : null)}>
        <Icon name={query === null ? 'search' : 'x'} size={16} />
      </button>
    </h2>
    <div className="j-stats" role="group" aria-label={t('jarvis.filter')}>
      {filters.map(key =>
        <button key={key} type="button" aria-pressed={scope === key} data-group={key}
          onClick={() => { setScope(key === scope ? 'all' : key); setLimit(pageSize); }}>
          <strong>{counts[key]}</strong><span>{t('jarvis.' + key)}</span>
        </button>)}
    </div>
    {query !== null && <input className="j-search" type="search" autoFocus value={query}
      placeholder={t('jarvis.search')} aria-label={t('jarvis.search')}
      onChange={e => { setLimit(pageSize); setQuery(e.target.value); }}
      onKeyDown={e => {
        if (e.key === 'Escape' && !e.nativeEvent.isComposing && e.keyCode !== 229) {
          e.preventDefault(); setQuery(null);
        }
      }} />}
    <div className="j-feed" key={scope} tabIndex={0} role="region" aria-label={t('jarvis.' + scope)}>
      {events && <button type="button" className="j-approvals" onClick={notices}>
        <Icon name="shield" size={16} />{t('jarvis.approvals', { count: approvals })}<Icon name="arrow-right" size={15} />
      </button>}
      {list.slice(0, limit).map(item => <WorkRow key={item.pane.id} item={item} workspace={names.get(item.pane.workspaceId)} open={open} />)}
      {!list.length && !events && <p className="j-empty">{t(needle ? 'sidebar.noSearchResults' : 'jarvis.empty.' + scope)}</p>}
      {list.length > limit && <button type="button" className="j-more" onClick={() => setLimit(limit + pageSize)}>{t('jarvis.more')}</button>}
    </div>
  </section>;
});
