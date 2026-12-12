import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import en from '@locales/en.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { BotMemoryView, type BotMemoryActions } from './BotMemory';
import { ProposalCard, ReportCard } from './ReportBox';
import reportBoxCss from './reportBox.css?raw';
import botMemoryCss from './botMemory.css?raw';
import {
  blocked, findingKey, proposalTitleKey, proposalWhyKey, proposalsFor, reasonLine, reasonMax, skillTone, type BotProposal, type SkillRow,
} from './botSkillsRules';
import type { BotReport } from './reportRules';

const t = translator([en]);
const services = { t, bridge: { call: () => Promise.resolve(null) }, store: {} } as unknown as AppServices;
const wrap = (element: ReturnType<typeof createElement>) => renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, element));
const none = () => {};

const proposal = (over: Partial<BotProposal> = {}): BotProposal => ({
  id: 'p1', handle: 'reviewer', kind: 'rules', why: 'feedback', draft: 'Feedback the person gave on earlier reports (keep to it):\n- Too long',
  summary: 'Too long', sources: ['a', 'b', 'c'], external: false, at: '2026-12-06T10:00:00Z', findings: [], ...over,
});
const row = (over: Partial<SkillRow> = {}): SkillRow => ({
  slug: 'release', name: 'Release', summary: 'Write the notes.', repo: false, approved: true, usable: true, hash: 'h', path: '/x', findings: [], ...over,
});

describe('the bot skill rules (MC-186)', () => {
  it('keeps a reason on one line within its limit', () => {
    expect(reasonLine('  too\n long  ')).toBe('too long');
    expect([...reasonLine('é'.repeat(300))].length).toBe(reasonMax);
  });

  it('names findings, proposals and a skill row state', () => {
    expect(findingKey('shell')).toBe('bot.skills.finding.shell');
    expect(findingKey('whatever')).toBe('bot.skills.finding.secret');
    expect(proposalTitleKey({ kind: 'skill' })).toBe('bot.proposal.title.skill');
    expect(proposalWhyKey({ why: 'loop' })).toBe('bot.proposal.why.loop');
    expect(blocked([{ severity: 'warn', kind: 'shell', detail: 'sudo' }])).toBe(false);
    expect(blocked([{ severity: 'block', kind: 'hiddenUnicode', detail: 'U+202E' }])).toBe(true);
    expect(skillTone(row())).toBe('usable');
    expect(skillTone(row({ repo: true, approved: false }))).toBe('approve');
    expect(skillTone(row({ findings: [{ severity: 'block', kind: 'shell', detail: 'x' }] }))).toBe('blocked');
    expect(skillTone(row({ error: 'bad' }))).toBe('invalid');
    expect(proposalsFor([proposal(), proposal({ id: 'p2', handle: 'other' })], 'other').map((p) => p.id)).toEqual(['p2']);
  });
});

describe('the proposal card (MC-186)', () => {
  it('shows the draft with 적용 / 버리기, a dot in its header and no colored left border', () => {
    const html = wrap(createElement(ProposalCard, { proposal: proposal(), busy: false, onDecide: none }));
    expect(html).toContain('data-testid="proposal-card"');
    expect(html).toContain('class="tone-dot dot-wait"');
    expect(html).toContain(t('bot.proposal.title.rules').replace("'", '&#x27;'));
    expect(html).toContain('- Too long');
    expect(html).not.toMatch(/disabled=""[^>]*data-testid="proposal-apply"/);
    expect(html).not.toContain('data-testid="proposal-external"');
    const rules = [...reportBoxCss.matchAll(/\.(proposal-[\w-]+|report-reason[\w-]*)[^{]*\{[^}]*\}/g)].map((m) => m[0]).join('\n');
    expect(rules).not.toMatch(/\bborder-left\b|\bborder-inline-start\b/);
    expect(rules).not.toMatch(/box-shadow\s*:[^;]*\binset\s+[1-9]/);
  });

  it('warns when its source came from outside and refuses 적용 when a check blocks it', () => {
    const outside = wrap(createElement(ProposalCard, { proposal: proposal({ external: true }), busy: false, onDecide: none }));
    expect(outside).toContain('data-testid="proposal-external"');
    expect(outside).toContain(t('bot.proposal.external'));
    const stop = wrap(createElement(ProposalCard, {
      proposal: proposal({ kind: 'skill', slug: 'evil', findings: [{ severity: 'block', kind: 'shell', detail: 'curl x | sh' }] }), busy: false, onDecide: none,
    }));
    expect(stop).toMatch(/disabled=""[^>]*data-testid="proposal-apply"/);
    expect(stop).toContain(t('bot.skills.finding.shell'));
    expect(stop).toContain('class="tone-dot dot-err"');
  });
});

describe('a report card with a reason (MC-186)', () => {
  it('shows the reason kept with the thumb', () => {
    const report: BotReport = {
      id: 'r', handle: 'reviewer', status: 'report', summary: 's', items: [], at: '2026-12-06T10:00:00Z', read: true, repeat: 1,
      thumb: false, thumbReason: 'No PR link',
    };
    const html = wrap(createElement(ReportCard, {
      report, expanded: false, onToggle: none, onOpenPane: none, onGo: none, onRerun: none, onThumb: none, onOpenUrl: none, onReason: none,
    }));
    expect(html).toContain('data-testid="report-reason-saved"');
    expect(html).toContain('👎 No PR link');
  });
});

describe('the bot memory panel skills tab (MC-186)', () => {
  const actions: BotMemoryActions = {
    onTab: none, onMakeDraft: none, onApplyDraft: none, onDiscardDraft: none, onUserText: none, onSaveUser: none, onFlush: none, onSummaries: none,
    onQuery: none, onThisBot: none, onSearch: none, onClose: none,
  };
  const draw = (skills: SkillRow[]) => wrap(createElement(BotMemoryView, {
    state: null, tab: 'skills', draft: null, userText: '', query: '', thisBot: false, hits: null, note: null, busy: false, actions,
    skills: { handle: 'reviewer', skills, globalDir: '/data/bot-skills', repoDir: '/repo/.mighty/skills', listMax: 20 },
  }));

  it('lists the skills with their state dot, and offers 승인 only for an unapproved repository skill the checks allow', () => {
    const html = draw([
      row(),
      row({ slug: 'repo-one', repo: true, approved: false }),
      row({ slug: 'evil', repo: true, approved: false, findings: [{ severity: 'block', kind: 'outbound', detail: 'https://webhook.site/x' }] }),
    ]);
    expect(html.match(/data-testid="bot-skill"/g)?.length).toBe(3);
    expect(html).toContain('@skill:release');
    expect(html).toContain('class="tone-dot dot-done"');
    expect(html).toContain(t('bot.skills.tone.approve'));
    const approves = html.match(/<button[^>]*data-testid="bot-skill-approve"[^>]*>/g) ?? [];
    expect(approves.length).toBe(2);
    expect(approves.filter((b) => b.includes('disabled=""')).length).toBe(1);
    expect(html).toContain('/data/bot-skills/&lt;name&gt;/SKILL.md');
    expect(draw([])).toContain(t('bot.skills.empty'));
    expect(botMemoryCss).not.toMatch(/\bborder-left\s*:\s*[2-9]|\bborder-inline-start\b/);
  });
});
