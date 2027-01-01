import { useEffect, useState } from 'react';
import tokens from '@tokens/design-tokens.json';
import { useServices } from '../app/context';
import { useOffers } from '../app/offers';
import type { AgentContextSnapshot } from '../context/agentContextModel';
import { ProviderMark } from '../conversation/ProviderMark';
import type { SlashCatalog } from './slash';

export interface Target { paneId: string; workspaceId: string; provider: string }

export function DesignTools({ target, selected, select, close }: {
  target: Target; selected: string; select: (value: string) => void; close: () => void;
}) {
  const { bridge, t } = useServices();
  const offers = useOffers();
  const { paneId, workspaceId, provider } = target;
  const context = offers.has('agentContextGet') && !offers.off('agentContextGet');
  const skills = offers.has('slashCommands') && !offers.off('slashCommands', paneId);
  const [names, setNames] = useState<string[]>([]);
  useEffect(() => {
    let live = true;
    const add = (kind: string, values: string[]) => {
      // Only pass identifiers. A server target, arguments, skill description or origin can contain secrets.
      const safe = values.filter(value => /^[a-z0-9][a-z0-9._:-]{0,63}$/i.test(value));
      if (live) setNames(old => [...new Set([...old, ...safe.map(name => kind + ' · ' + name)])].sort());
    };
    if (skills) void bridge.call<SlashCatalog>('slashCommands', { paneId }).then(result => {
      add(t('composer.studio.skill'), result?.scanned.filter(row => !row.action).map(row => row.invocation) ?? []);
    }).catch(() => {});
    if (context) void bridge.call<AgentContextSnapshot>('agentContextGet', { workspaceId }).then(result => {
      const id = provider === 'antigravity' ? 'gemini' : provider;
      if (result) add('MCP', [
        ...result.externalMcpServers.filter(server => server.provider === id).map(server => server.name),
        ...result.builtinMcpServers.filter(server => server.active && server.providers.includes(id)).map(server => server.name),
      ]);
    }).catch(() => {});
    return () => { live = false; };
  }, [bridge, context, paneId, provider, skills, t]);
  if (!context && !skills) return null;
  return <div className="wb-tools">
    <label>{t('composer.studio.tools')}
      <select value={selected} onChange={event => select(event.target.value)}>
        <option value="">{t('composer.studio.none')}</option>
        {names.map(name => <option key={name}>{name}</option>)}
      </select>
    </label>
    {context && <button type="button" className="composer-text-button" onClick={() => {
      close();
      window.dispatchEvent(new CustomEvent('mighty:open-agent-context', { detail: { workspaceId, paneId } }));
    }}>{t('composer.studio.manage')}</button>}
  </div>;
}

function Widget({ layout }: { layout: number }) {
  const { t } = useServices();
  const usage = <div className="wb-stack">
    <strong>{t('composer.studio.remaining')}</strong>
    <div className={layout === 1 ? 'wb-flex' : 'wb-stack'}>
      {['Codex', 'Claude', 'Gemini'].map((name, i) => {
        const percent = [72, 48, 85][i]!;
        return <div className="wb-reading" key={name}>
          <span><ProviderMark provider={name.toLowerCase()} size={12} brand={false} /> {name}</span>
          <b>{percent}%</b>
          {layout === 0 && <span className="usage-bar"><span className="usage-bar-fill" style={{ width: percent + '%' }} /></span>}
          {layout === 1 && <svg viewBox="0 0 50 50" aria-hidden="true">
            <circle cx="25" cy="25" r="21" pathLength="100" stroke="var(--track)" />
            <circle cx="25" cy="25" r="21" pathLength="100" stroke="var(--accent)" strokeDasharray={percent + ' 100'} />
          </svg>}
        </div>;
      })}
    </div>
  </div>;
  const jobs = <div className="wb-stack">
    <strong>{t('composer.studio.jobs')}</strong>
    {['approval', 'running'].map(key => <span key={key}>● {t('composer.studio.' + key)}</span>)}
  </div>;
  return <div className={'wb-layout wb-' + layout}>
    {layout === 2 ? jobs : usage}
    {layout === 2 ? usage : jobs}
  </div>;
}

export function DesignPreview({ widget, layout, light, topics }: {
  widget: boolean; layout: number; light: boolean; topics: string[];
}) {
  const { t } = useServices();
  const theme = light ? tokens.light : tokens.dark;
  return <div className="wb-canvas">
    <div className="wb-mock" style={{
      background: theme.card, color: theme.ink, borderColor: theme.line,
      '--accent': theme.accent, '--track': theme.track, '--line': theme.line, '--subtle': theme.cardRaised,
    } as React.CSSProperties}>
      {widget ? <Widget layout={layout} /> : <div className={'wb-generic wb-' + layout}>
        {topics.map((topic, i) => <div className="wb-topic" key={i}>
          <strong>{topic}</strong><i /><i />
        </div>)}
      </div>}
    </div>
    <small>{t('composer.studio.example')}</small>
  </div>;
}
