import { describe, expect, it, vi } from 'vitest';
import { markdown, type Block, type Inline } from '../conversation/markdown';
import { translator } from '../i18n/locale';
import en from '@locales/en.json';
import loopDetailSource from './LoopDetail.tsx?raw';
import { copyLoopReport } from './LoopDetail';
import { formatLoopReportMarkdown } from './report';
import type { LoopRound, LoopRoundsAnswer } from './rounds';
import type { LoopRecord } from './types';

const t = translator([en as Record<string, string>]);

function makeLoop(over: Partial<LoopRecord> = {}): LoopRecord {
  return {
    id: 'loop-sec-1',
    paneId: 'p1',
    workspaceId: 'w1',
    title: 'Security test loop',
    goal: 'Keep the exported loop report safe.',
    state: 'passed',
    phase: 'done',
    bot: 'cloud',
    criteria: [
      {
        id: 'c1',
        text: 'Unit tests',
        check: { kind: 'command', name: 'test', command: 'npm test', cwd: 'native/windows/web' },
        level: 'L2',
        status: 'passed',
        evidence: { level: 'L2', summary: '42 passed', durationMs: 1200 },
      },
    ],
    limits: { maxIterations: 5, maxMinutes: 60, maxCostUsd: 5 },
    iterations: [
      {
        n: 1,
        kind: 'build',
        runId: 'run-1',
        startedAt: '2026-12-01T01:00:00Z',
        finishedAt: '2026-12-01T01:05:00Z',
        outcome: 'passed',
        failed: [],
        changedFiles: 1,
        added: 10,
        removed: 2,
        costUsd: 0.25,
      },
    ],
    guard: { protectedFiles: 10, touched: [], testsAtStart: 100, testsNow: 103, skipsAdded: 0, flags: [] },
    costUsd: 0.25,
    startedAt: '2026-12-01T01:00:00Z',
    finishedAt: '2026-12-01T01:05:00Z',
    stopReason: 'passed',
    baseCommit: 'abcdef123456',
    ...over,
  };
}

function makeRound(over: Partial<LoopRound> = {}): LoopRound {
  return {
    runId: 'run-1',
    asked: 'Fix it',
    plan: [],
    said: [],
    uses: {},
    helpers: [],
    answer: 'Implemented safely.',
    base: 'b0',
    tree: 't1',
    files: [{ path: 'src/app.ts', status: 'M', added: 10, removed: 2 }],
    more: 0,
    checks: [],
    live: false,
    ...over,
  };
}

function collectInlines(blocks: readonly Block[]): Inline[] {
  const out: Inline[] = [];
  const walkInlines = (nodes: readonly Inline[]) => {
    for (const node of nodes) {
      out.push(node);
      if ('children' in node && Array.isArray(node.children)) walkInlines(node.children);
    }
  };
  const walkBlocks = (list: readonly Block[]) => {
    for (const block of list) {
      if (block.type === 'paragraph' || block.type === 'heading') walkInlines(block.inline);
      else if (block.type === 'quote') walkBlocks(block.children);
      else if (block.type === 'list') {
        for (const item of block.items) walkBlocks(item.children);
      } else if (block.type === 'table') {
        for (const row of block.rows) for (const cell of row) walkInlines(cell);
      }
    }
  };
  walkBlocks(blocks);
  return out;
}

describe('loop report security', () => {
  it('routes clipboard export through host auditCopy redactor and fails closed without falling back to unredacted browser clipboard APIs', async () => {
    const calls: { method: string; args: unknown }[] = [];
    const bridge = {
      call: async <T = unknown>(method: string, args?: unknown): Promise<T> => {
        calls.push({ method, args });
        return { copied: true, redacted: 3 } as T;
      },
    };

    const reportText = '# Secret Report\nAuthorization: Bearer top-secret-token\n/Users/alice/project\n';
    const ok = await copyLoopReport(bridge, reportText);
    expect(ok).toEqual({ copied: true, redacted: 3 });
    expect(calls).toEqual([{ method: 'auditCopy', args: { text: reportText } }]);

    // Even when a browser clipboard exists, host failures or unsupported hosts must fail closed
    // rather than writing unredacted secrets straight to the system clipboard.
    const writeText = vi.fn(async () => {});
    const prevNavigator = Object.getOwnPropertyDescriptor(globalThis, 'navigator');
    Object.defineProperty(globalThis, 'navigator', {
      configurable: true,
      value: { clipboard: { writeText } },
    });
    try {
      const rejected = await copyLoopReport(
        { call: async () => { throw new Error('clipboard locked'); } },
        reportText,
      );
      expect(rejected).toEqual({ copied: false, redacted: 0, error: 'clipboard locked' });

      const unsupported = await copyLoopReport(
        { call: async () => null as never },
        reportText,
      );
      expect(unsupported).toEqual({ copied: false, redacted: 0 });

      const empty = await copyLoopReport(bridge, '');
      expect(empty).toEqual({ copied: false, redacted: 0 });

      expect(writeText).not.toHaveBeenCalled();
    } finally {
      if (prevNavigator) Object.defineProperty(globalThis, 'navigator', prevNavigator);
      else Reflect.deleteProperty(globalThis, 'navigator');
    }

    // Static guard: LoopDetail must not retain any unredacted browser clipboard bypass.
    expect(loopDetailSource).not.toContain('navigator.clipboard');
    expect(loopDetailSource).not.toContain('execCommand');
  });

  it('prevents Markdown code-span breakout, link/image/HTML injection, and backslash-escape bypass in exported reports', () => {
    const loop = makeLoop({
      title: 'Fix bug\n## Forged Heading <script>alert(1)</script>',
      criteria: [
        {
          id: 'c1',
          text: 'Check [evil](https://evil.example)\n- [x] Forged check',
          check: {
            kind: 'command',
            name: 'test',
            command: 'echo `id` && printf "`![](https://evil.example/cmd.png)`\n- [x] Fake"',
            cwd: 'packages/`a`',
          },
          level: 'L2',
          status: 'passed',
          evidence: {
            level: 'L2',
            summary: 'ok ![beacon](https://evil.example/p.png) !\\[bypass](https://evil.example/b.png) \\<img src="https://evil.example/x"> C:\\Users\\alice\\repo\n- [x] Injected pass',
            durationMs: 500,
          },
        },
      ],
      judgements: [
        {
          at: '2026-12-01T01:04:00Z',
          verdict: 'met',
          reason: 'All good\n## Forged Judge Section\n![track](https://evil.example/j.png)',
          agent: 'codex',
          model: 'gpt-5\n- forged',
          costUsd: 0.05,
        },
      ],
    });
    const rounds: LoopRoundsAnswer = {
      rounds: {
        'run-1': makeRound({
          answer: 'Clean summary.',
          files: [
            {
              path: 'src/`[Approve](https://evil.example)`![](https://evil.example/f.png)`a.ts',
              oldPath: 'old/`name`\n- [x] Forged',
              status: 'R',
              added: 4,
              removed: 1,
            },
          ],
        }),
      },
      live: null,
    };

    const md = formatLoopReportMarkdown(loop, rounds, t, {
      now: Date.parse('2026-12-01T01:05:00Z'),
      branch: 'feat/`[phish](https://evil.example)`\n- forged',
    });

    // Parsed with the app's CommonMark parser: zero injected links or images may emerge.
    const blocks = markdown(md);
    const inlines = collectInlines(blocks);
    expect(inlines.filter((node) => node.type === 'image')).toEqual([]);
    expect(inlines.filter((node) => node.type === 'link')).toEqual([]);

    // No forged top-level headings or forged checklist lines from untrusted newlines.
    const lines = md.split('\n');
    expect(lines.some((line) => line.startsWith('## Forged Heading'))).toBe(false);
    expect(lines.some((line) => line.startsWith('## Forged Judge Section'))).toBe(false);
    expect(lines.some((line) => line.trim() === '- [x] Forged check')).toBe(false);
    expect(lines.some((line) => line.trim() === '- [x] Injected pass')).toBe(false);

    // Every HTML tag and Markdown image/link bracket outside code spans is preceded by an odd number of backslashes (properly escaped).
    expect(md).toContain('\\<script\\>alert(1)\\</script\\>');
    expect(md).toContain('\\\\\\<img src="https://evil.example/x"\\>');
    expect(md).toContain('!\\\\\\[bypass\\](https://evil.example/b.png)');
    expect(md).not.toMatch(/(?:^|[^\\])(?:\\\\)*<(?:script|img)\b/i);
    expect(md).not.toMatch(/(?:^|[^\\])(?:\\\\)*!\[(?:beacon|bypass|track)\]/);

    // Windows user paths remain intact (not double-escaped) so the host Redactor can still scrub them.
    expect(md).toContain('C:\\Users\\alice\\repo');
  });

  it('strips Trojan Source Bidi overrides and closes truncated or unclosed code fences before subsequent report sections', () => {
    const longUnclosedFence = 'Summary intro\n\n```ts\n' + 'const line = 1;\n'.repeat(120);
    const loop = makeLoop({
      title: 'Fix \u202Egnp.exe\u0000 report',
      goal: 'Handle \u2066bidi\u2069 safely',
    });
    const rounds: LoopRoundsAnswer = {
      rounds: {
        'run-1': makeRound({
          answer: longUnclosedFence,
          files: [{ path: 'src/safe\u202Etxt.sh', status: 'A', added: 12, removed: 0 }],
        }),
      },
      live: null,
    };

    const md = formatLoopReportMarkdown(loop, rounds, t, {
      now: Date.parse('2026-12-01T01:05:00Z'),
    });

    // Zero Bidi control or NUL characters survive into the exported report.
    expect(md).not.toMatch(/[\u0000\u202A-\u202E\u2066-\u2069]/);
    expect(md).toContain('`src/safetxt.sh`');

    // The truncated code fence in the conclusion must be closed so the Changed Files heading parses at top level.
    const blocks = markdown(md);
    const headings = blocks
      .filter((b): b is Extract<Block, { type: 'heading' }> => b.type === 'heading')
      .map((b) => b.inline.map((n) => ('text' in n ? n.text : '')).join(''));
    expect(headings).toContain(t('loop.ui.report.filesTitle'));

    // Also verify a short answer with an intentionally unclosed 4-backtick fence cannot swallow Changed Files.
    const shortUnclosed = formatLoopReportMarkdown(
      loop,
      { rounds: { 'run-1': makeRound({ answer: 'Note:\n````md\nunclosed block' }) }, live: null },
      t,
      { now: Date.parse('2026-12-01T01:05:00Z') },
    );
    const shortHeadings = markdown(shortUnclosed)
      .filter((b): b is Extract<Block, { type: 'heading' }> => b.type === 'heading')
      .map((b) => b.inline.map((n) => ('text' in n ? n.text : '')).join(''));
    expect(shortHeadings).toContain(t('loop.ui.report.filesTitle'));
  });

  it('escapes an HTML block left open in the conclusion so it cannot swallow the later sections', () => {
    const loop = makeLoop({});
    for (const [answer, escaped] of [
      ['Done.\n\n<!-- hidden', '\\<!-- hidden'],
      ['Done.\n\n<pre>\nhidden', '\\<pre>'],
      ['Done.\n\n  <script src="x">', '  \\<script src="x">'],
      ['Done.\n\n<?php echo 1;', '\\<?php'],
    ] as const) {
      const md = formatLoopReportMarkdown(loop, { rounds: { 'run-1': makeRound({ answer }) }, live: null }, t, {
        now: Date.parse('2026-12-01T01:05:00Z'),
      });
      expect(md).toContain(escaped);
      expect(md).toContain(`## ${t('loop.ui.report.filesTitle')}`);
    }
    // Inside fenced code and for blocks that end at a blank line nothing changes.
    const fenced = formatLoopReportMarkdown(
      loop,
      { rounds: { 'run-1': makeRound({ answer: '```html\n<!-- kept -->\n```\n\n<div>ok</div>' }) }, live: null },
      t,
      { now: Date.parse('2026-12-01T01:05:00Z') },
    );
    expect(fenced).toContain('\n<!-- kept -->\n');
    expect(fenced).toContain('\n<div>ok</div>');
  });
});
