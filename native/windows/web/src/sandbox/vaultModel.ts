// MC-185: the credential vault as the sandbox box reads it (vault.rs `vaultGet` / `vaultSave` / `vaultDelete`) and the checks the
// form makes before it sends (the host checks again; these only spare a round trip). A secret is sent once, on save, and never comes
// back: an entry only says whether its secret is kept.

export interface VaultEntryView {
  name: string;
  hosts: string[];
  header?: string | null;
  createdAt?: string | null;
  /** The keychain holds its secret. */
  hasSecret: boolean;
  /** `mighty-vault-placeholder-<name>`: what the run sees in place of the secret. */
  placeholder: string;
  /** `MIGHTY_VAULT_<NAME>`. */
  envName: string;
  /** `MIGHTY_VAULT_<NAME>_URL`: the relay's address on the run's proxy. */
  urlEnvName: string;
}

export interface VaultListing {
  entries: VaultEntryView[];
  max: number;
}

/** What the form holds. */
export interface VaultForm {
  name: string;
  hosts: string;
  header: string;
  secret: string;
}

export const EMPTY_FORM: VaultForm = { name: '', hosts: '', header: '', secret: '' };

/** The header the form suggests. */
export const HEADER_HINT = 'Authorization: Bearer {secret}';

/** Whether `name` is an entry name: lowercase letters and digits, `-` and `_`, starting with a letter or digit, 32 at most. */
export function validName(name: string): boolean {
  return /^[a-z0-9][a-z0-9_-]{0,31}$/.test(name);
}

/** Whether a header template is one line `Name: value` with `{secret}` exactly once (empty: substitution only). */
export function validHeader(header: string): boolean {
  const text = header.trim();
  if (!text) return true;
  const at = text.indexOf(':');
  if (at <= 0) return false;
  const name = text.slice(0, at).trim();
  const value = text.slice(at + 1).trim();
  if (!/^[A-Za-z0-9!#$%&'*+\-.^_`|~]{1,64}$/.test(name)) return false;
  if (['host', 'content-length', 'transfer-encoding', 'connection', 'proxy-connection', 'keep-alive', 'upgrade', 'te'].includes(name.toLowerCase())) return false;
  return value.split('{secret}').length === 2 && !/[\u0000-\u001f\u007f]/.test(value);
}

/** The first problem with the form (a locale key), or null. `editing`: the entry exists, so its secret may be left as kept. */
export function formProblem(form: VaultForm, editing: boolean): string | null {
  if (!validName(form.name.trim())) return 'vault.error.name';
  if (!form.hosts.split(/\r?\n/).some((line) => line.trim())) return 'vault.error.noHosts';
  if (!validHeader(form.header)) return 'vault.error.header';
  if (!editing && !form.secret) return 'vault.error.secretNeeded';
  if (form.secret && (form.secret.length < 8 || /[\u0000-\u001f\u007f]/.test(form.secret) || form.secret.trim() !== form.secret)) return 'vault.error.secret';
  return null;
}

/** The form filled from an entry (never its secret). */
export function formOf(entry: VaultEntryView): VaultForm {
  return { name: entry.name, hosts: entry.hosts.join('\n'), header: entry.header ?? '', secret: '' };
}
