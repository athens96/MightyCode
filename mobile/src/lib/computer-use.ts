import type { MobilePermission } from '@/api/types';

export type MobileComputerUseRole = 'screen' | 'browser';

export interface MobileComputerUseBadge {
  role: MobileComputerUseRole;
  tool: string;
  roleKey: 'computerUse.role.screen' | 'computerUse.role.browser';
  safetyNoteKey: 'computerUse.approval.safetyNote';
}

const SCREEN_TOOLS = new Set(['cua-driver', 'cua-driver-rs', 'cuadriver', 'agent-desktop', '@vercel-labs/agent-desktop']);
const BROWSER_TOOLS = new Set(['agent-browser', '@vercel-labs/agent-browser', 'playwright-cli', '@playwright/cli']);

function stripHidden(text: string): string {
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

function stemOf(token: string): string {
  const cleaned = token.replace(/^['"]+|['"]+$/g, '');
  const parts = cleaned.split(/[/\\]/);
  return (parts[parts.length - 1] ?? cleaned).toLowerCase().replace(/\.(exe|cmd|bat|ps1|app)$/, '');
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
 * Classifies a shell command or summary string into a screen-hand or browser-hand computer-use badge (O(N), ReDoS-free).
 */
export function classifyMobileComputerUseText(raw: string): MobileComputerUseBadge | null {
  if (!raw) return null;
  const cleaned = stripHidden(raw).trim();
  if (!cleaned) return null;

  const prefix = cleaned.split(' · ')[0]?.trim().toLowerCase() ?? '';
  if (prefix === 'cua-driver' || prefix === 'agent-desktop') {
    return {
      role: 'screen',
      tool: prefix,
      roleKey: 'computerUse.role.screen',
      safetyNoteKey: 'computerUse.approval.safetyNote',
    };
  }
  if (prefix === 'agent-browser' || prefix === 'playwright-cli') {
    return {
      role: 'browser',
      tool: prefix,
      roleKey: 'computerUse.role.browser',
      safetyNoteKey: 'computerUse.approval.safetyNote',
    };
  }

  const bounded = cleaned.length > 4096 ? cleaned.slice(0, 4096) : cleaned;
  const segments = bounded.split(/[;\n|&]+/);
  let browser: MobileComputerUseBadge | null = null;

  for (const segment of segments) {
    const tokens = segment.trim().split(/\s+/).filter(Boolean);
    let idx = 0;
    while (idx < tokens.length && /^[A-Za-z_][A-Za-z0-9_]*=/.test(tokens[idx]!)) idx++;
    while (idx < tokens.length) {
      const s = stemOf(tokens[idx]!);
      if (s === 'env') {
        idx++;
        while (idx < tokens.length && (tokens[idx]!.startsWith('-') || /^[A-Za-z_][A-Za-z0-9_]*=/.test(tokens[idx]!))) {
          const flag = tokens[idx]!;
          if ((flag === '-u' || flag === '-C') && idx + 1 < tokens.length) {
            idx += 2;
          } else if (flag === '-S' && idx + 1 < tokens.length) {
            const inner = tokens[idx + 1]!.replace(/^['"]+|['"]+$/g, '');
            const nested = classifyMobileComputerUseText(inner);
            if (nested?.role === 'screen') return nested;
            if (nested && !browser) browser = nested;
            idx += 2;
          } else if (flag.startsWith('--split-string=')) {
            const inner = flag.slice('--split-string='.length).replace(/^['"]+|['"]+$/g, '');
            const nested = classifyMobileComputerUseText(inner);
            if (nested?.role === 'screen') return nested;
            if (nested && !browser) browser = nested;
            idx++;
          } else {
            idx++;
          }
        }
        continue;
      }
      if (s === 'npx' || s === 'bunx' || s === 'uvx' || s === 'pnpx') {
        idx++;
        while (idx < tokens.length && tokens[idx]!.startsWith('-')) {
          const flag = tokens[idx]!;
          if ((flag === '-p' || flag === '--package') && idx + 1 < tokens.length) {
            idx += 2;
          } else if ((flag === '-c' || flag === '--call') && idx + 1 < tokens.length) {
            const inner = tokens[idx + 1]!.replace(/^['"]+|['"]+$/g, '');
            const nested = classifyMobileComputerUseText(inner);
            if (nested?.role === 'screen') return nested;
            if (nested && !browser) browser = nested;
            idx += 2;
          } else {
            idx++;
          }
        }
        continue;
      }
      if (s === 'nohup' || s === 'command' || s === 'exec') {
        idx++;
        while (idx < tokens.length && tokens[idx]!.startsWith('-')) idx++;
        continue;
      }
      break;
    }
    const candidate = tokens[idx];
    if (!candidate) continue;
    const stem = stemOf(candidate);
    const bare = stripNpmVersion(candidate);

    if (SCREEN_TOOLS.has(stem) || SCREEN_TOOLS.has(bare) || bare.includes('cuadriver.app')) {
      return {
        role: 'screen',
        tool: stem === 'agent-desktop' || bare.includes('agent-desktop') ? 'agent-desktop' : 'cua-driver',
        roleKey: 'computerUse.role.screen',
        safetyNoteKey: 'computerUse.approval.safetyNote',
      };
    }
    if (!browser && (BROWSER_TOOLS.has(stem) || BROWSER_TOOLS.has(bare))) {
      browser = {
        role: 'browser',
        tool: stem === 'playwright-cli' || bare.includes('playwright') ? 'playwright-cli' : 'agent-browser',
        roleKey: 'computerUse.role.browser',
        safetyNoteKey: 'computerUse.approval.safetyNote',
      };
    }
  }
  return browser;
}

/**
 * Returns true when the mobile approval card should render the computer-use safety reminder
 * without duplicating it if the host already included the same reminder in `summary`.
 */
export function shouldShowMobileSafetyNote(summary: string | undefined, safetyNote: string): boolean {
  const note = safetyNote.trim();
  if (!note) return false;
  return !(summary ?? '').includes(note);
}

/**
 * Inspects a mobile permission request to surface screen/browser role and data-not-instructions reminder.
 */
export function detectMobileComputerUse(permission: Pick<MobilePermission, 'toolName' | 'headline' | 'summary' | 'fields'>): MobileComputerUseBadge | null {
  const candidates = [
    permission.headline ?? '',
    permission.summary ?? '',
    ...permission.fields.map((f) => f.value),
    permission.toolName,
  ];
  let firstBrowser: MobileComputerUseBadge | null = null;
  for (const text of candidates) {
    const matched = classifyMobileComputerUseText(text);
    if (matched) {
      if (matched.role === 'screen') return matched;
      if (!firstBrowser) firstBrowser = matched;
    }
  }
  return firstBrowser;
}
