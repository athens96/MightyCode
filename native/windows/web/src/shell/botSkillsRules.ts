// MC-186: the bots' skills (SKILL.md) and the proposals made from the person's feedback, apart from their drawing: the 봇 알림 tab's
// proposal cards (ReportBox.tsx) and the bot memory panel's 스킬 tab (BotMemory.tsx). The host is bot_skills.rs.

/** What the host's static checks found in a skill or a draft (`scan_skill`): a blocking one refuses its approval and 적용. */
export interface SkillFinding {
  severity: 'block' | 'warn';
  kind: 'hiddenUnicode' | 'shell' | 'outbound' | 'secret' | string;
  detail: string;
}

/** `botProposals`' cards: lines for a bot's instructions, or a SKILL.md saved as one of the person's. */
export interface BotProposal {
  id: string;
  handle: string;
  pane?: string | null;
  kind: 'rules' | 'skill' | string;
  why: 'feedback' | 'longRun' | 'loop' | string;
  draft: string;
  slug?: string | null;
  summary: string;
  sources: string[];
  /** Its source came from outside (a webhook, GitHub, Linear, an MCP poll). */
  external: boolean;
  at: string;
  findings: SkillFinding[];
}

/** One skill of `botSkillsState`. */
export interface SkillRow {
  slug: string;
  name: string;
  summary: string;
  error?: string | null;
  repo: boolean;
  approved: boolean;
  usable: boolean;
  hash: string;
  path: string;
  findings: SkillFinding[];
}

export interface SkillsState {
  handle?: string | null;
  skills: SkillRow[];
  globalDir: string;
  repoDir?: string | null;
  listMax: number;
}

/** The longest reason the host keeps, in characters. */
export const reasonMax = 200;

/** A reason as the host keeps it: one line, single-spaced, at most [`reasonMax`] characters. */
export function reasonLine(text: string): string {
  return [...text.split(/\s+/).filter(Boolean).join(' ')].slice(0, reasonMax).join('');
}

export function blocked(findings: readonly SkillFinding[]): boolean {
  return findings.some((f) => f.severity === 'block');
}

/** The locale key of a finding's kind. */
export function findingKey(kind: string): string {
  switch (kind) {
    case 'hiddenUnicode': return 'bot.skills.finding.hiddenUnicode';
    case 'shell': return 'bot.skills.finding.shell';
    case 'outbound': return 'bot.skills.finding.outbound';
    default: return 'bot.skills.finding.secret';
  }
}

/** The locale key of a proposal's title. */
export function proposalTitleKey(p: Pick<BotProposal, 'kind'>): string {
  return p.kind === 'skill' ? 'bot.proposal.title.skill' : 'bot.proposal.title.rules';
}

/** The locale key of why a proposal was made. */
export function proposalWhyKey(p: Pick<BotProposal, 'why'>): string {
  return p.why === 'loop' ? 'bot.proposal.why.loop' : p.why === 'longRun' ? 'bot.proposal.why.longRun' : 'bot.proposal.why.feedback';
}

/** The proposals of the bot shown (all of them without one), newest first as the host sends them. */
export function proposalsFor(list: readonly BotProposal[], handle: string | null): BotProposal[] {
  return list.filter((p) => handle === null || p.handle === handle);
}

/** A skill row's state, for its chip: usable, waiting for approval (a repository's), changed or refused. */
export type SkillTone = 'usable' | 'approve' | 'blocked' | 'invalid';

export function skillTone(row: SkillRow): SkillTone {
  if (row.error) return 'invalid';
  if (blocked(row.findings)) return 'blocked';
  if (row.repo && !row.approved) return 'approve';
  return 'usable';
}

export const skillToneDots: Record<SkillTone, string> = { usable: 'dot-done', approve: 'dot-wait', blocked: 'dot-err', invalid: 'dot-err' };
export const skillToneKeys: Record<SkillTone, string> = {
  usable: 'bot.skills.tone.usable',
  approve: 'bot.skills.tone.approve',
  blocked: 'bot.skills.tone.blocked',
  invalid: 'bot.skills.tone.invalid',
};
