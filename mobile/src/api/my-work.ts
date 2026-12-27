// One current pane list per computer. A bot may also refer to the same pane.
// Notification dots, background work and completed results are not requests.
export interface WorkPane {
  id: string;
  hostId?: string;
  pendingQuestions?: number;
  pendingPermissions?: number;
  /** The subset of pendingPermissions the web client cannot answer, even with response rights. */
  computerPermissions?: number;
  /** Older desktop snapshots only supplied a total. Never guess the split from a dot. */
  waitingCount?: number;
  /** A terminal prompt in the web view. Separate from the pane's decision cards. */
  hostOnly?: boolean;
  /** No live snapshot of this computer. Do not present cached counts as actionable. */
  connected?: boolean;
}

const count = (n?: number): number => n !== undefined && Number.isSafeInteger(n) && n > 0 ? n : 0;

/** Counts for the same visible scope. Each pane is authoritative for all its cards. */
export function summarizeWork(
  panes: readonly WorkPane[],
  { respond = true, connected = true }: { respond?: boolean; connected?: boolean } = {},
) {
  const summary = {
    windows: 0, requests: 0, questions: 0, permissions: 0, unspecified: 0,
    computer: 0, checking: !connected,
  };
  if (!connected) return summary;
  const seen = new Set<string>();
  for (const pane of panes) {
    if (pane.connected === false) {
      summary.checking = true;
      continue;
    }
    const questions = count(pane.pendingQuestions);
    const permissions = count(pane.pendingPermissions);
    const computer = Math.min(permissions, count(pane.computerPermissions));
    const unspecified = Math.max(0, count(pane.waitingCount) - questions - permissions);
    const requests = questions + permissions - computer + unspecified;
    if (!requests && !computer && !pane.hostOnly) continue;
    const key = JSON.stringify([pane.hostId, pane.id]);
    if (seen.has(key)) continue;
    seen.add(key);
    summary.computer += computer + (pane.hostOnly ? 1 : 0);
    if (!respond) {
      summary.computer += requests;
      continue;
    }
    if (requests) summary.windows++;
    summary.requests += requests;
    summary.questions += questions;
    summary.permissions += permissions - computer;
    summary.unspecified += unspecified;
  }
  return summary;
}

export type WorkSummary = ReturnType<typeof summarizeWork>;

/** Each client supplies its own locale lookup. Keep the units identical on every surface. */
export function workText(t: (key: string, values?: Record<string, string>) => string) {
  return {
    title: t('myWork.title'),
    checking: t('myWork.checking'),
    empty: t('myWork.empty'),
    summary: ({ windows, requests }: WorkSummary) =>
      t('myWork.summary', { windows: String(windows), requests: String(requests) }),
    breakdown: ({ questions, permissions, unspecified }: WorkSummary) => [
      questions && t('myWork.questions', { count: String(questions) }),
      permissions && t('myWork.permissions', { count: String(permissions) }),
      unspecified && t('myWork.requests', { count: String(unspecified) }),
    ].filter(Boolean).join(' · '),
    requests: (count: number) => t('myWork.requests', { count: String(count) }),
    computer: (count: number) => t('myWork.computer', { count: String(count) }),
    bots: (count: number) => t('myWork.bots', { count: String(count) }),
    results: (count: number) => t('myWork.results', { count: String(count) }),
  };
}
