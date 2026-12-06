// MC-185: the credential vault inside the sandbox box: the entries (each with a status dot, its hosts, its header and the variables a
// run gets), a form to add or change one (the secret in a password field, sent once and never shown again), and removal. The vault
// is the app's, for every sandboxed workspace with the allow list on; it is shown here because the sandbox's proxy carries it.
import { useEffect, useState } from 'react';
import { useServices } from '../app/context';
import { EMPTY_FORM, HEADER_HINT, formOf, formProblem, type VaultForm, type VaultListing } from './vaultModel';

export function VaultSection({ disabled }: { disabled?: boolean }) {
  const { bridge, t } = useServices();
  const [listing, setListing] = useState<VaultListing | null>(null);
  const [form, setForm] = useState<VaultForm>(EMPTY_FORM);
  const [editing, setEditing] = useState<string | null>(null);
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [asking, setAsking] = useState<string | null>(null);

  useEffect(() => {
    void bridge.call<VaultListing>('vaultGet', {}).then((next) => { if (next) setListing(next); }, (reason: unknown) => setError(String(reason instanceof Error ? reason.message : reason)));
  }, [bridge]);

  const close = () => { setOpen(false); setEditing(null); setForm(EMPTY_FORM); setError(null); };

  const save = async () => {
    const problem = formProblem(form, editing !== null);
    if (problem) { setError(t(problem)); return; }
    setBusy(true);
    setError(null);
    try {
      const next = await bridge.call<VaultListing>('vaultSave', {
        name: form.name.trim(), hosts: form.hosts, header: form.header.trim(), secret: form.secret || null,
      });
      if (next) setListing(next);
      close();
    } catch (reason: unknown) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setForm((prev) => ({ ...prev, secret: '' }));
      setBusy(false);
    }
  };

  const remove = async (name: string) => {
    setBusy(true);
    setError(null);
    try {
      const next = await bridge.call<VaultListing>('vaultDelete', { name });
      if (next) setListing(next);
      setAsking(null);
    } catch (reason: unknown) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setBusy(false);
    }
  };

  const entries = listing?.entries ?? [];
  const full = listing ? entries.length >= listing.max : true;
  const field = (key: keyof VaultForm, label: string, help?: string, extra?: { placeholder?: string; password?: boolean; lines?: boolean; locked?: boolean }) => (
    <label className="sandbox-field">
      <span>{label}</span>
      {extra?.lines ? (
        <textarea className="dialog-field sandbox-lines mono" rows={2} value={form[key]} spellCheck={false} data-testid={'vault-' + key}
          onChange={(event) => setForm((prev) => ({ ...prev, [key]: event.target.value }))} />
      ) : (
        <input className="dialog-field mono" type={extra?.password ? 'password' : 'text'} value={form[key]} placeholder={extra?.placeholder}
          autoComplete="off" spellCheck={false} disabled={extra?.locked} data-testid={'vault-' + key}
          onChange={(event) => setForm((prev) => ({ ...prev, [key]: event.target.value }))} />
      )}
      {help && <span className="sandbox-help">{help}</span>}
    </label>
  );

  return (
    <section className="sandbox-blocked vault-section" data-testid="vault-section">
      <strong>{t('vault.title')}</strong>
      <span className="sandbox-help">{t('vault.intro')}</span>
      <span className="sandbox-help">{t('vault.httpsNote')}</span>
      {entries.length === 0 ? <span className="sandbox-help">{t('vault.empty')}</span> : (
        <ul className="vault-list">
          {entries.map((entry) => (
            <li key={entry.name} className="vault-entry" data-testid={'vault-entry-' + entry.name}>
              <div className="vault-entry-head">
                <span className={'tone-dot ' + (entry.hasSecret ? 'dot-done' : 'dot-wait')} aria-hidden="true" />
                <span className="mono vault-name">{entry.name}</span>
                <span className="sandbox-help">{t(entry.hasSecret ? 'vault.kept' : 'vault.missing')}</span>
                <span className="sandbox-grow" />
                {asking === entry.name ? (
                  <>
                    <button type="button" className="btn" onClick={() => setAsking(null)} disabled={busy}>{t('vault.cancel')}</button>
                    <button type="button" className="btn" data-testid={'vault-delete-yes-' + entry.name} onClick={() => void remove(entry.name)} disabled={busy}>{t('vault.delete')}</button>
                  </>
                ) : (
                  <>
                    <button type="button" className="btn" disabled={busy || disabled} onClick={() => { setEditing(entry.name); setForm(formOf(entry)); setOpen(true); setError(null); }}>{t('vault.edit')}</button>
                    <button type="button" className="btn" disabled={busy || disabled} data-testid={'vault-delete-' + entry.name} onClick={() => setAsking(entry.name)}>{t('vault.delete')}</button>
                  </>
                )}
              </div>
              <span className="sandbox-help mono">{entry.hosts.join(', ')}{entry.header ? ' · ' + entry.header : ''}</span>
              <span className="sandbox-help mono">{t('vault.env', { env: entry.envName, url: entry.urlEnvName })}</span>
            </li>
          ))}
        </ul>
      )}
      {open ? (
        <div className="vault-form" data-testid="vault-form">
          {field('name', t('vault.name'), undefined, { placeholder: 'github', locked: editing !== null })}
          {field('hosts', t('vault.hosts'), t('vault.hostsHelp'), { lines: true })}
          {field('header', t('vault.header'), t('vault.headerHelp'), { placeholder: HEADER_HINT })}
          {field('secret', t('vault.secret'), t(editing ? 'vault.secretKeep' : 'vault.secretHelp'), { password: true })}
          <div className="sandbox-row">
            <span className="sandbox-grow" />
            <button type="button" className="btn" onClick={close} disabled={busy}>{t('vault.cancel')}</button>
            <button type="button" className="btn primary" data-testid="vault-save" onClick={() => void save()} disabled={busy}>{t('vault.save')}</button>
          </div>
        </div>
      ) : (
        <div className="sandbox-row">
          <button type="button" className="btn" data-testid="vault-new" disabled={busy || disabled || full} onClick={() => { setEditing(null); setForm(EMPTY_FORM); setOpen(true); setError(null); }}>{t('vault.new')}</button>
        </div>
      )}
      {error && <span className="tone-text-err" data-testid="vault-error">{error}</span>}
    </section>
  );
}
