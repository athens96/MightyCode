import type { Card } from '../cards/types';
import type { RunSession } from '../store/models';

export type ComputerUseRole = 'screen' | 'browser';

export interface ComputerUseActivity {
  role: ComputerUseRole;
  tool: string;
  summary: string;
  waiting: boolean;
}

export interface ComputerUsePermissions {
  applicable: boolean;
  accessibility: boolean;
  screenRecording: boolean;
  granted: boolean;
}

const MAX_LOG_TAIL_SCAN = 40;
const MAX_SUMMARY_CHARS = 72;

const SCREEN_TOOLS = new Set(['cua-driver', 'cua-driver-rs', 'cuadriver', 'agent-desktop', '@vercel-labs/agent-desktop']);
const BROWSER_TOOLS = new Set(['agent-browser', '@vercel-labs/agent-browser', 'playwright-cli', '@playwright/cli']);

function stripHiddenChars(text: string): string {
  let hasHidden = false;
  for (let i = 0; i < text.length; i++) {
    const code = text.charCodeAt(i);
    if (
      code === 0x00ad ||
      (code >= 0x200b && code <= 0x200f) ||
      (code >= 0x202a && code <= 0x202e) ||
      (code >= 0x2060 && code <= 0x2069) ||
      code === 0xfeff
    ) {
      hasHidden = true;
      break;
    }
  }
  if (!hasHidden) return text;
  let out = '';
  for (let i = 0; i < text.length; i++) {
    const code = text.charCodeAt(i);
    const hidden =
      code === 0x00ad ||
      (code >= 0x200b && code <= 0x200f) ||
      (code >= 0x202a && code <= 0x202e) ||
      (code >= 0x2060 && code <= 0x2069) ||
      code === 0xfeff;
    if (!hidden) out += text[i];
  }
  return out;
}

/**
 * Sound zero-allocation O(N) subsequence prefilter matching case-insensitive `cua`, `desktop`, `browser`,
 * or `playwright` so normal streaming tool logs short-circuit without splitting or allocating arrays.
 */
function mayContainComputerUse(text: string): boolean {
  let i1 = 0; // cua
  let i2 = 0; // desktop
  let i3 = 0; // browser
  let i4 = 0; // playwright
  const p1 = 'cua';
  const p2 = 'desktop';
  const p3 = 'browser';
  const p4 = 'playwright';
  let start = 0;
  while (start < text.length && text.charCodeAt(start) <= 32) start++;
  const limit = Math.min(text.length, start + 4096);
  for (let i = start; i < limit; i++) {
    let code = text.charCodeAt(i);
    if (code >= 65 && code <= 90) code += 32;
    if (code === p1.charCodeAt(i1) && ++i1 === p1.length) return true;
    if (code === p2.charCodeAt(i2) && ++i2 === p2.length) return true;
    if (code === p3.charCodeAt(i3) && ++i3 === p3.length) return true;
    if (code === p4.charCodeAt(i4) && ++i4 === p4.length) return true;
  }
  return false;
}

function normalizeToken(token: string): string {
  const cleaned = token.replace(/^['"]+|['"]+$/g, '');
  const parts = cleaned.split(/[/\\]/);
  const last = (parts[parts.length - 1] ?? cleaned).toLowerCase();
  return last.replace(/\.(exe|cmd|bat|ps1|app)$/, '');
}

function stripNpmVersion(token: string): string {
  const lower = token.replace(/^['"]+|['"]+$/g, '').toLowerCase();
  if (lower.startsWith('@')) {
    const at = lower.indexOf('@', 1);
    return at > 1 ? lower.slice(0, at) : lower;
  }
  const at = lower.indexOf('@');
  return at > 0 ? lower.slice(0, at) : lower;
}

/**
 * Classifies a command line or formatted computer-use summary in linear O(N) time without regex backtracking.
 */
export function classifyComputerUseText(raw: string): { role: ComputerUseRole; tool: string } | null {
  const hosted = /^(?:mcp__mighty[-_]terminal__)?(mighty_computer|mighty_browser_research|mighty_web_test|mighty_browser_shared_tab)(?:$|\s|\()/.exec(raw);
  if (hosted) return { role: hosted[1] === 'mighty_computer' ? 'screen' : 'browser', tool: hosted[1]! };
  if (!raw || !mayContainComputerUse(raw)) return null;
  const cleaned = stripHiddenChars(raw).trim();
  if (!cleaned) return null;

  // Match formatted summary prefix from Mighty Code channels: "cua-driver · click (Safari)"
  const prefix = cleaned.split(' · ')[0]?.trim().toLowerCase() ?? '';
  if (prefix === 'cua-driver' || prefix === 'agent-desktop') {
    return { role: 'screen', tool: prefix };
  }
  if (prefix === 'agent-browser' || prefix === 'playwright-cli') {
    return { role: 'browser', tool: prefix };
  }

  // Scan command segments separated by shell operators (linear split, bounded to first 4 KiB).
  const bounded = cleaned.length > 4096 ? cleaned.slice(0, 4096) : cleaned;
  const segments = bounded.split(/[;\n|&]+/);
  let browserMatch: { role: ComputerUseRole; tool: string } | null = null;

  for (const segment of segments) {
    const tokens = segment.trim().split(/\s+/).filter(Boolean);
    let idx = 0;
    while (idx < tokens.length && /^[A-Za-z_][A-Za-z0-9_]*=/.test(tokens[idx]!)) idx++;
    while (idx < tokens.length) {
      const stem = normalizeToken(tokens[idx]!);
      if (stem === 'env') {
        idx++;
        while (idx < tokens.length && (tokens[idx]!.startsWith('-') || /^[A-Za-z_][A-Za-z0-9_]*=/.test(tokens[idx]!))) {
          const flag = tokens[idx]!;
          if ((flag === '-u' || flag === '-C') && idx + 1 < tokens.length) {
            idx += 2;
          } else if (flag === '-S' && idx + 1 < tokens.length) {
            const inner = tokens[idx + 1]!.replace(/^['"]+|['"]+$/g, '');
            const nested = classifyComputerUseText(inner);
            if (nested?.role === 'screen') return nested;
            if (nested && !browserMatch) browserMatch = nested;
            idx += 2;
          } else if (flag.startsWith('--split-string=')) {
            const inner = flag.slice('--split-string='.length).replace(/^['"]+|['"]+$/g, '');
            const nested = classifyComputerUseText(inner);
            if (nested?.role === 'screen') return nested;
            if (nested && !browserMatch) browserMatch = nested;
            idx++;
          } else {
            idx++;
          }
        }
        continue;
      }
      if (stem === 'npx' || stem === 'bunx' || stem === 'uvx' || stem === 'pnpx') {
        idx++;
        while (idx < tokens.length && tokens[idx]!.startsWith('-')) {
          const flag = tokens[idx]!;
          if ((flag === '-p' || flag === '--package') && idx + 1 < tokens.length) {
            idx += 2;
          } else if ((flag === '-c' || flag === '--call') && idx + 1 < tokens.length) {
            const inner = tokens[idx + 1]!.replace(/^['"]+|['"]+$/g, '');
            const nested = classifyComputerUseText(inner);
            if (nested?.role === 'screen') return nested;
            if (nested && !browserMatch) browserMatch = nested;
            idx += 2;
          } else {
            idx++;
          }
        }
        continue;
      }
      if (stem === 'nohup' || stem === 'command' || stem === 'exec') {
        idx++;
        while (idx < tokens.length && tokens[idx]!.startsWith('-')) idx++;
        continue;
      }
      break;
    }
    const candidate = tokens[idx];
    if (!candidate) continue;
    const stem = normalizeToken(candidate);
    const bare = stripNpmVersion(candidate);

    if (SCREEN_TOOLS.has(stem) || SCREEN_TOOLS.has(bare) || bare.includes('cuadriver.app')) {
      return { role: 'screen', tool: stem === 'agent-desktop' || bare.includes('agent-desktop') ? 'agent-desktop' : 'cua-driver' };
    }
    if (!browserMatch && (BROWSER_TOOLS.has(stem) || BROWSER_TOOLS.has(bare))) {
      browserMatch = {
        role: 'browser',
        tool: stem === 'playwright-cli' || bare.includes('playwright') ? 'playwright-cli' : 'agent-browser',
      };
    }
  }
  return browserMatch;
}

function clipOneLine(text: string): string {
  // Strip control characters (except whitespace) and Unicode Bidi/zero-width marks so screen/web text cannot garble the header pill.
  const clean = stripHiddenChars(text).replace(/[\u0000-\u0008\u000B\u000C\u000E-\u001F\u007F-\u009F\u061C]/g, '');
  const single = clean.replace(/\s+/g, ' ').trim();
  return single.length > MAX_SUMMARY_CHARS ? single.slice(0, MAX_SUMMARY_CHARS - 1) + '…' : single;
}

/**
 * Detects active or approval-waiting computer-use activity for a pane in bounded O(1) time.
 * Prioritizes higher-risk screen-hand requests over browser-hand requests across pending permission cards.
 * Returns null when the pane is idle without a pending computer-use approval card (clean header when unused).
 */
export function detectComputerUseActivity(session: RunSession, cards: readonly Card[]): ComputerUseActivity | null {
  let firstBrowserCard: ComputerUseActivity | null = null;
  for (const card of cards) {
    if (card.kind !== 'permission') continue;
    const sources = [
      card.tool,
      card.headline ?? '',
      card.summary ?? '',
      ...card.fields.map((f) => f.value),
    ];
    for (const source of sources) {
      const matched = classifyComputerUseText(source);
      if (matched) {
        const activity: ComputerUseActivity = {
          role: matched.role,
          tool: matched.tool,
          summary: matched.tool.startsWith('mighty_') ? matched.tool : clipOneLine(card.headline || card.summary || matched.tool),
          waiting: true,
        };
        if (matched.role === 'screen') {
          return activity;
        }
        if (!firstBrowserCard) {
          firstBrowserCard = activity;
        }
        break;
      }
    }
  }
  if (firstBrowserCard) return firstBrowserCard;

  if (session.status !== 'running') return null;

  const logs = session.logs;
  const start = Math.max(0, logs.length - MAX_LOG_TAIL_SCAN);
  for (let i = logs.length - 1; i >= start; i--) {
    const act = logs[i]?.activity;
    if (!act) continue;
    if (act.state !== 'running' && act.state !== 'waiting') continue;
    const matched = classifyComputerUseText(act.toolName ?? '') ?? classifyComputerUseText(act.summary);
    if (matched) {
      return {
        role: matched.role,
        tool: matched.tool,
        summary: matched.tool.startsWith('mighty_') ? matched.tool : clipOneLine(act.summary || matched.tool),
        waiting: act.state === 'waiting',
      };
    }
  }
  return null;
}

/**
 * Whether to show the non-intrusive macOS Accessibility / Screen Recording permission bar in the pane.
 */
export function shouldShowMacPermissionBar(
  activity: ComputerUseActivity | null,
  permissions: ComputerUsePermissions | null,
  remote: boolean,
  mirror: boolean,
): boolean {
  return !remote && !mirror && activity?.role === 'screen' && permissions !== null && permissions.applicable && !permissions.granted;
}
