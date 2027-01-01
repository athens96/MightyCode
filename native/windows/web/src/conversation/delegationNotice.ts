// A delegation notice as the human reads it. The parent's run gets the pointer text delegation writes (mighty-delegation
// delivery.rs `notice_text`: "[Mighty Code notice <id>] Your child <child> reported revision <n>. …"); the queue's held rows
// and the conversation show a short chip instead — the child pane's title and what happened — with that text as the tooltip.

export type NoticeOutcome = 'reported' | 'endedWithoutReport' | 'failedToStart' | 'waitingForPermission';

export interface DelegationNotice {
  /** The child pane's id (a child's id is its pane's). */
  childId: string;
  outcome: NoticeOutcome;
  revision?: number;
  /** The whole notice as the agent read it. */
  raw: string;
}

// Match only delivery.rs pointers. A quoted pointer followed by the user's own words stays a request.
const HEAD = /^\[Mighty (?:Code|Claude) notice [\w-]+\] Your child ([\w-]+)(.*)$/;
const REPORT = /^ reported revision (\d+)\.(?: Read the report with child_status; merge it with merge when it is right\.)?$/;
const ENDED = /^'s run ended without a new report; its report revision is still (\d+)\.(?: Call child_status to see where it stands\.)?$/;
const WAIT = /^'s run stopped waiting for permission: its agent refused actions it was not allowed to run, and its report revision is still (\d+)\. It has not failed\. Call child_status to see the refused actions and its mode; once a human allows them on the child's card or changes its mode, send it a follow_up to carry on\.$/;
const FAILED = /^ could not be started\.(?: Only a human can discard it, from its card\.)?$/;

export function parseDelegationNotice(text: string): DelegationNotice | null {
  const raw = text.trim();
  const match = HEAD.exec(raw);
  if (!match) return null;
  const childId = match[1]!;
  const said = match[2]!;
  if (FAILED.test(said)) return { childId, outcome: 'failedToStart', raw };
  const patterns = [['reported', REPORT], ['endedWithoutReport', ENDED], ['waitingForPermission', WAIT]] as const;
  for (const [outcome, pattern] of patterns) {
    const revision = Number(pattern.exec(said)?.[1]);
    if (Number.isSafeInteger(revision)) return { childId, outcome, revision, raw };
  }
  return null;
}

/**
 * A request's words split into the notices that lead it (held notices go first, each its own paragraph, delivery.rs `release`)
 * and the rest, which may be empty when the run was only notices.
 */
export function leadingNotices(text: string): { notices: DelegationNotice[]; rest: string } {
  if (!text.trimStart().startsWith('[Mighty ')) return { notices: [], rest: text };
  const parts = text.split(/\r?\n\r?\n/);
  const notices: DelegationNotice[] = [];
  let index = 0;
  for (; index < parts.length; index++) {
    const notice = parseDelegationNotice(parts[index]!);
    if (!notice) break;
    notices.push(notice);
  }
  return { notices, rest: notices.length === 0 ? text : parts.slice(index).join('\n\n') };
}

type Translate = (key: string, subs?: Readonly<Record<string, string | number>>) => string;

/** The chip's words after the title, in the language. */
export function noticeWords(outcome: NoticeOutcome, t: Translate): string {
  switch (outcome) {
    case 'waitingForPermission': return t('queue.notice.waitingForPermission');
    case 'reported': return t('queue.notice.reported');
    case 'endedWithoutReport': return t('queue.notice.endedWithoutReport');
    case 'failedToStart': return t('queue.notice.failedToStart');
  }
}

/** The child's pane title, or the generic name once its pane is gone. */
export function noticeTitle(notice: DelegationNotice, sessions: readonly { id: string; title: string }[], t: Translate): string {
  const title = sessions.find((session) => session.id === notice.childId)?.title.trim();
  return title || t('queue.notice.child');
}
