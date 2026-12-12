/**
 * The plan steps of a live progress card (MC-275): what kind of step each is, where it stands, and which of them the card
 * shows.
 *
 * The steps code (`progress.steps` in a progress push, from native/tauri/crates/mighty-remote/src/push/steps.rs) is one
 * ASCII character per step, in plan order:
 *
 * | kind      | done | current | pending |
 * |-----------|------|---------|---------|
 * | `analyze` | `a`  | `A`     | `1`     |
 * | `work`    | `w`  | `W`     | `2`     |
 * | `verify`  | `v`  | `V`     | `3`     |
 * | `finish`  | `f`  | `F`     | `4`     |
 *
 * Any other character reads as a pending `work` step, so a newer host's code still draws.
 */

export type StepKind = 'analyze' | 'work' | 'verify' | 'finish';
export type StepState = 'done' | 'current' | 'pending' | 'failed';

export interface ProgressStep {
  kind: StepKind;
  state: StepState;
}

/** The longest steps code the phone reads (the host sends none for a longer plan). */
export const MAX_STEPS_CODE = 60;
/** How many steps the card shows at once; the rest are counted at the ends. */
export const MAX_VISIBLE_STEPS = 5;

const KINDS: readonly StepKind[] = ['analyze', 'work', 'verify', 'finish'];
const DONE = 'awvf';
const CURRENT = 'AWVF';
const PENDING = '1234';
const FAILED = '5678';

/** The steps of a steps code, or undefined for anything that is not a string of 1 to `MAX_STEPS_CODE` characters. */
export function parseStepsCode(value: unknown): ProgressStep[] | undefined {
  if (typeof value !== 'string' || value.length === 0 || value.length > MAX_STEPS_CODE) return undefined;
  return [...value].map((c): ProgressStep => {
    const done = DONE.indexOf(c);
    if (done >= 0) return { kind: KINDS[done]!, state: 'done' };
    const current = CURRENT.indexOf(c);
    if (current >= 0) return { kind: KINDS[current]!, state: 'current' };
    const failed = FAILED.indexOf(c);
    if (failed >= 0) return { kind: KINDS[failed]!, state: 'failed' };
    const pending = PENDING.indexOf(c);
    return { kind: pending >= 0 ? KINDS[pending]! : 'work', state: 'pending' };
  });
}

/** The steps code of a list of steps (the inverse of `parseStepsCode`). */
export function stepsCode(steps: readonly ProgressStep[]): string {
  return steps
    .map((s) => {
      const index = Math.max(0, KINDS.indexOf(s.kind));
      return (s.state === 'done' ? DONE : s.state === 'current' ? CURRENT : s.state === 'failed' ? FAILED : PENDING)[index]!;
    })
    .join('');
}

// Copied byte for byte from native/tauri/crates/mighty-remote/src/push/steps.rs: keep them in step. They run on lower-cased
// text; an English keyword must start a word, CJK keywords match anywhere.
const ANALYZE = String.raw`(?:^|[^a-z0-9_])(?:investigat|inspect|explor|reads?(?:[^a-z0-9_]|$)|reading|search|finds?(?:[^a-z0-9_]|$)|finding|look(?:s|ing)?\s+(?:at|into|for|over|through)|plan(?:s|ned|ning)?(?:[^a-z0-9_]|$)|design|research|analy[sz]|understand|diagnos|audit)|조사|확인|파악|분석|읽|찾|설계|살펴|탐색|계획|調査|確認|把握|分析|読|探|検索|設計|計画|調べ|调查|确认|了解|阅读|查找|搜索|设计|规划|计划|查看|研究`;
const WORK = String.raw`(?:^|[^a-z0-9_])(?:implement|edit|writ(?:e|es|ing)(?:[^a-z0-9_]|$)|wrote|rewrit|fix|add(?:s|ed|ing)?(?:[^a-z0-9_]|$)|creat|make(?:s)?(?:[^a-z0-9_]|$)|making|updat|refactor|chang|modif|renam|remov|delet|migrat|port(?:s|ed|ing)?(?:[^a-z0-9_]|$)|wire|wiring|replac|extract|introduc|draft)|구현|수정|작성|추가|만들|고치|고침|변경|반영|개선|리팩|삭제|제거|적용|바꾸|바꿔|옮기|実装|修正|作成|追加|変更|書き|書く|直す|直し|改善|削除|实现|修改|修复|编写|添加|新增|创建|更改|改进|删除|重构|替换`;
const VERIFY = String.raw`(?:^|[^a-z0-9_])(?:test|check(?:s|ed|ing|list)?(?:[^a-z0-9_]|$)|verif|lint|typecheck|tsc(?:[^a-z0-9_]|$)|build|rebuild|compil|review|validat|clippy|jest|vitest|pytest|ci(?:[^a-z0-9_]|$)|qa(?:[^a-z0-9_]|$)|smoke)|(?:동작|빌드|테스트)\s*확인|검사|테스트|빌드|리뷰|검토|검증|점검|컴파일|検証|テスト|ビルド|レビュー|検査|チェック|コンパイル|测试|检查|构建|编译|审查|验证|评审`;
const FINISH = String.raw`(?:^|[^a-z0-9_])(?:commit|merg|releas|deploy|git\s+push|push(?:es|ed|ing)?\s+to|clean\s*up|wrap(?:s|ped|ping)?\s+up|report(?:s|ed|ing)?(?:[^a-z0-9_]|$)|publish|ship(?:s|ped|ping)?(?:[^a-z0-9_]|$)|finaliz|finish|hand\s*off|install(?:s|ed|ing)?\s+(?:the\s+)?(?:app|build|release|update)|update\s+(?:the\s+)?(?:task|ticket|issue)|close\s+(?:the\s+)?(?:task|ticket|issue))|커밋|병합|머지|배포|릴리스|릴리즈|(?:변경|코드|작업)\s*정리|설치\s*대기|일감\s*(?:갱신|업데이트|완료)|(?:^|\s)보고|(?:결과|작업|완료)\s*보고|마무리|푸시|コミット|マージ|リリース|デプロイ|プッシュ|整理|報告|仕上げ|公開|提交|合并|发布|部署|推送|清理|报告|收尾`;
const SEPARATORS = String.raw`[·•,，、;；/→&+]|->|\s(?:and|then)\s|\s및\s|그리고|然后|并且|そして`;

/** The keyword patterns, exported so a test can hold them to the host's copy. */
export const STEP_PATTERN_SOURCES = { ANALYZE, WORK, VERIFY, FINISH, SEPARATORS } as const;

/** In pipeline order: on a tie, and for a compound step, the later kind wins. */
const PATTERNS: ReadonlyArray<{ kind: StepKind; source: string }> = [
  { kind: 'analyze', source: ANALYZE },
  { kind: 'work', source: WORK },
  { kind: 'verify', source: VERIFY },
  { kind: 'finish', source: FINISH },
];
const COMPILED = PATTERNS.map((p) => ({ kind: p.kind, first: new RegExp(p.source), all: new RegExp(p.source, 'g') }));
const SEPARATOR = new RegExp(SEPARATORS);
const KIND_ORDER: Record<StepKind, number> = { analyze: 0, work: 1, verify: 2, finish: 3 };

/** Hangul or kana: a language that puts the verb last. */
function verbFinal(text: string): boolean {
  for (let i = 0; i < text.length; i += 1) {
    const c = text.charCodeAt(i);
    if ((c >= 0xac00 && c <= 0xd7a3) || (c >= 0x1100 && c <= 0x11ff) || (c >= 0x3130 && c <= 0x318f) || (c >= 0x3040 && c <= 0x30ff)) {
      return true;
    }
  }
  return false;
}

function partKind(part: string): StepKind | undefined {
  const last = verbFinal(part);
  let best: { at: number; kind: StepKind } | undefined;
  for (const pattern of COMPILED) {
    let at: number | undefined;
    if (last) {
      pattern.all.lastIndex = 0;
      for (let m = pattern.all.exec(part); m !== null; m = pattern.all.exec(part)) {
        at = m.index + m[0].length;
        if (m[0].length === 0) pattern.all.lastIndex += 1;
      }
    } else {
      at = pattern.first.exec(part)?.index;
    }
    if (at === undefined) continue;
    if (best === undefined || (last ? at >= best.at : at <= best.at)) best = { at, kind: pattern.kind };
  }
  return best?.kind;
}

/**
 * The kind of a step from its text, in English, Korean, Japanese or Chinese; `work` when nothing matches. The rule (the
 * host's `step_kind` has the same one):
 * 1. The text is cut into parts at list separators (`·`, `,`, `/`, `、`, `→`, `&`, `+`, ` and `, ` then `, ` 및 `, ...).
 * 2. In each part the verb decides: in a part with Hangul or kana (the verb comes last) the keyword that ends last wins
 *    ("빌드 확인" is a check, "코드 확인" a look), otherwise the keyword that starts first.
 * 3. A compound step (two or more parts with a kind) takes the latest kind in the order analyze, work, verify, finish:
 *    "검사·커밋·맥 빌드 설치 대기" is a `finish` step.
 */
export function stepKindFromText(text: string): StepKind {
  const kinds = text
    .toLowerCase()
    .split(SEPARATOR)
    .map(partKind)
    .filter((k): k is StepKind => k !== undefined);
  if (kinds.length === 0) return 'work';
  return kinds.reduce((a, b) => (KIND_ORDER[b] > KIND_ORDER[a] ? b : a));
}

/** The kind the overall phase suggests for the step in progress when nothing else says. */
export function stepKindFromPhase(phase: string): StepKind {
  switch (phase) {
    case 'analyzing':
      return 'analyze';
    case 'verifying':
      return 'verify';
    case 'finishing':
      return 'finish';
    default:
      return 'work';
  }
}

/** The step the card is about: the first current one, else the first pending one, else the last. */
export function focusStepIndex(steps: readonly ProgressStep[]): number {
  const current = steps.findIndex((s) => s.state === 'current');
  if (current >= 0) return current;
  const pending = steps.findIndex((s) => s.state === 'pending');
  return pending >= 0 ? pending : steps.length - 1;
}

export interface StepWindow {
  /** The steps the card shows, at most `MAX_VISIBLE_STEPS`. */
  steps: ProgressStep[];
  /** The plan steps left out before and after them. */
  hiddenBefore: number;
  hiddenAfter: number;
  /** The focus step's place among `steps` (-1 when there are none). */
  focus: number;
}

/** The steps to show: always the focus step, about in the middle (start = clamp(focus − 2, 0, total − 5)). */
export function windowSteps(steps: readonly ProgressStep[], max = MAX_VISIBLE_STEPS): StepWindow {
  const total = steps.length;
  if (total === 0) return { steps: [], hiddenBefore: 0, hiddenAfter: 0, focus: -1 };
  const focus = focusStepIndex(steps);
  const size = Math.max(1, Math.floor(max));
  const start = Math.max(0, Math.min(focus - Math.floor(size / 2), total - size));
  const visible = steps.slice(start, start + size);
  return { steps: visible, hiddenBefore: start, hiddenAfter: total - start - visible.length, focus: focus - start };
}
