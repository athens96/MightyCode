import { useMemo, useState } from 'react';
import { useServices, useStoreSelector } from '../app/context';
import { ALL_AGENT_PROVIDERS, PROVIDER_DISPLAY_NAMES, isValidExternalMcpName, isValidMcpHttpUrl,
  type BuiltinMcpServer, type ExternalMcpServer } from './agentContextModel';
import { requestStatus } from './mcpStatus';

interface Props {
  workspaceId?: string | null;
  paneId?: string | null;
  builtin: BuiltinMcpServer[];
  external: ExternalMcpServer[];
  disabled: boolean;
  refresh: () => void;
  login: (name: string, url: string, key: string) => void;
}

export function McpConnections({ workspaceId, paneId, builtin, external, disabled, refresh, login }: Props) {
  const { t } = useServices();
  const session = useStoreSelector((state) => state.snapshot?.sessions.find((s) => s.id === paneId && s.workspaceId === workspaceId));
  const [selected, select] = useState('');
  const rows = useMemo(() => {
    const providers = [...ALL_AGENT_PROVIDERS].sort((a, b) => Number(b === session?.provider) - Number(a === session?.provider));
    return providers.flatMap((provider) => {
      const servers = external.filter((s) => s.provider === provider && isValidExternalMcpName(s.name));
      const names = new Set([...servers.map((s) => s.name), ...builtin.filter((s) => s.active && s.providers.includes(provider)).map((s) => s.name)]);
      return [...names].map((name) => {
        const matches = servers.filter((s) => s.name === name);
        const url = matches.length === 1 ? matches[0]?.url : undefined;
        return { name, provider, url, key: provider + ':' + name, ...requestStatus(session, name, provider) };
      }).sort((a, b) => (b.observedAt ?? 0) - (a.observedAt ?? 0));
    });
  }, [builtin, external, session]);
  const active = rows.find((row) => row.key === selected) ?? rows[0];
  if (!active) return null;
  const reason = active.turn === 'excluded' ? 'excluded' : active.connection;
  return (
    <section className="agent-ctx-section" data-testid="mcp-connections">
      <header className="agent-ctx-section-head">
        <strong>{t('agentContext.link.title')}</strong>
        <span className="agent-ctx-count-pill">{t('agentContext.link.total', {
          count: rows.filter((r) => r.connection === 'ready').length, total: rows.length,
        })}</span>
      </header>
      <p className="agent-ctx-section-note">{t('agentContext.link.note')}</p>
      <div className="agent-ctx-links">
        {rows.map((row) => (
          <button type="button" className="agent-ctx-link" key={row.key} aria-pressed={active.key === row.key}
            onClick={() => select(row.key)}>
            <span><strong>{row.name}</strong><small>{PROVIDER_DISPLAY_NAMES[row.provider]}</small></span>
            <span>{t('agentContext.link.' + row.turn)}<small>{row.tools
              ? t('agentContext.link.tools', { count: row.tools }) : t('agentContext.link.noCount')}</small></span>
            <span className="agent-ctx-signal" data-state={row.connection}>{t('agentContext.link.' + row.connection)}</span>
          </button>
        ))}
      </div>
      <div className="agent-ctx-server-card" aria-live="polite">
        <div className="agent-ctx-card-top">
          <strong>{active.name} · {PROVIDER_DISPLAY_NAMES[active.provider]} · {t('agentContext.link.' + active.connection)}</strong>
          {active.observedAt !== undefined && <small>{new Date(active.observedAt).toLocaleString()}</small>}
        </div>
        <p className="agent-ctx-section-note">{t('agentContext.link.next.' + reason)}</p>
        <div className="agent-ctx-srv-actions">
          <button type="button" className="btn small" disabled={disabled} onClick={refresh}>{t('integrations.refresh')}</button>
          {active.connection === 'auth' && active.url && isValidMcpHttpUrl(active.url) &&
            <button type="button" className="btn small" disabled={disabled}
              onClick={() => login(active.name, active.url!, active.key)}>{t('agentContext.oauthLogin')}</button>}
        </div>
      </div>
    </section>
  );
}
