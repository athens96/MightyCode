//! The kind and state of each plan step on the phone's live card (MC-275).
//!
//! The host sends one character per todo item in `progress.steps`, so the phone can draw a node per step with a glyph for
//! what the step does. The item's text never leaves the host: only the code does.
//!
//! # The steps code
//!
//! One ASCII character per step, in plan order. The character carries the kind and the state together:
//!
//! | kind      | done | current | pending |
//! |-----------|------|---------|---------|
//! | `analyze` | `a`  | `A`     | `1`     |
//! | `work`    | `w`  | `W`     | `2`     |
//! | `verify`  | `v`  | `V`     | `3`     |
//! | `finish`  | `f`  | `F`     | `4`     |
//!
//! Digits 5 through 8 encode failed steps in the same kind order.
//! Lower case is done, upper case is current (the item in progress), and the digits 1 to 4 are pending (in the order
//! analyze, work, verify, finish). The phone reads any other character as a pending `work` step. The code is sent only for
//! a plan of at most [`MAX_STEPS`] items, and its length is always the plan's `total`.
//!
//! # Which kind a step is
//!
//! [`step_kind`] looks for keywords (English, Korean, Japanese and Chinese) of four kinds: `analyze` (investigate, read,
//! plan, 조사·확인·분석), `work` (implement, edit, fix, 구현·수정·작성), `verify` (test, check, build, review, 검사·빌드·검토,
//! 빌드 확인) and `finish` (commit, merge, release, deploy, 커밋·배포·코드 정리·설치 대기·결과 보고). A step with none of them
//! is `work`. When a step
//! names several:
//!
//! 1. The text is cut into parts at list separators (`·`, `,`, `/`, `、`, `→`, `&`, `+`, ` and `, ` then `, ` 및 `, ...).
//! 2. In each part the verb decides. Korean and Japanese put the verb last, so in a part with Hangul or kana the keyword
//!    that ends last wins ("빌드 확인" is a check, "코드 확인" a look); in any other part (English, Chinese) the keyword that
//!    starts first wins. Keywords at the same place go to the later kind in the order analyze, work, verify, finish.
//! 3. A compound step (two or more parts with a kind) takes the latest kind in that order: "검사·커밋·맥 빌드 설치 대기"
//!    checks and then wraps up, so it is a `finish` step.
//!
//! The phone has the same rule and the same keyword patterns (`mobile/src/lib/push/steps.ts`) for the steps it reads from
//! the host's live state.

use std::sync::LazyLock;

use regex::Regex;

/// The longest plan the host sends a steps code for.
pub const MAX_STEPS: usize = 60;

/// What a step does. The order is the pipeline order: a compound step takes the latest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StepKind {
    Analyze,
    Work,
    Verify,
    Finish,
}

/// Where a step stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StepState {
    Done,
    Current,
    Pending,
    Failed,
}

const DONE: [char; 4] = ['a', 'w', 'v', 'f'];
const CURRENT: [char; 4] = ['A', 'W', 'V', 'F'];
const FAILED: [char; 4] = ['5', '6', '7', '8'];
const PENDING: [char; 4] = ['1', '2', '3', '4'];

/// The steps code character of one step (see the module docs).
pub fn step_code(kind: StepKind, state: StepState) -> char {
    let index = kind as usize;
    match state {
        StepState::Done => DONE[index],
        StepState::Current => CURRENT[index],
        StepState::Pending => PENDING[index],
        StepState::Failed => FAILED[index],
    }
}

/// Whether `c` is a character of the steps code.
pub fn is_step_code(c: char) -> bool {
    DONE.contains(&c) || CURRENT.contains(&c) || PENDING.contains(&c) || FAILED.contains(&c)
}

// The patterns run on lower-cased text. They are copied byte for byte into mobile/src/lib/push/steps.ts: keep them in step.
// An English keyword must start a word (`(?:^|[^a-z0-9_])`); CJK keywords match anywhere.
const ANALYZE: &str = r"(?:^|[^a-z0-9_])(?:investigat|inspect|explor|reads?(?:[^a-z0-9_]|$)|reading|search|finds?(?:[^a-z0-9_]|$)|finding|look(?:s|ing)?\s+(?:at|into|for|over|through)|plan(?:s|ned|ning)?(?:[^a-z0-9_]|$)|design|research|analy[sz]|understand|diagnos|audit)|조사|확인|파악|분석|읽|찾|설계|살펴|탐색|계획|調査|確認|把握|分析|読|探|検索|設計|計画|調べ|调查|确认|了解|阅读|查找|搜索|设计|规划|计划|查看|研究";
const WORK: &str = r"(?:^|[^a-z0-9_])(?:implement|edit|writ(?:e|es|ing)(?:[^a-z0-9_]|$)|wrote|rewrit|fix|add(?:s|ed|ing)?(?:[^a-z0-9_]|$)|creat|make(?:s)?(?:[^a-z0-9_]|$)|making|updat|refactor|chang|modif|renam|remov|delet|migrat|port(?:s|ed|ing)?(?:[^a-z0-9_]|$)|wire|wiring|replac|extract|introduc|draft)|구현|수정|작성|추가|만들|고치|고침|변경|반영|개선|리팩|삭제|제거|적용|바꾸|바꿔|옮기|実装|修正|作成|追加|変更|書き|書く|直す|直し|改善|削除|实现|修改|修复|编写|添加|新增|创建|更改|改进|删除|重构|替换";
const VERIFY: &str = r"(?:^|[^a-z0-9_])(?:test|check(?:s|ed|ing|list)?(?:[^a-z0-9_]|$)|verif|lint|typecheck|tsc(?:[^a-z0-9_]|$)|build|rebuild|compil|review|validat|clippy|jest|vitest|pytest|ci(?:[^a-z0-9_]|$)|qa(?:[^a-z0-9_]|$)|smoke)|(?:동작|빌드|테스트)\s*확인|검사|테스트|빌드|리뷰|검토|검증|점검|컴파일|検証|テスト|ビルド|レビュー|検査|チェック|コンパイル|测试|检查|构建|编译|审查|验证|评审";
const FINISH: &str = r"(?:^|[^a-z0-9_])(?:commit|merg|releas|deploy|git\s+push|push(?:es|ed|ing)?\s+to|clean\s*up|wrap(?:s|ped|ping)?\s+up|report(?:s|ed|ing)?(?:[^a-z0-9_]|$)|publish|ship(?:s|ped|ping)?(?:[^a-z0-9_]|$)|finaliz|finish|hand\s*off|install(?:s|ed|ing)?\s+(?:the\s+)?(?:app|build|release|update)|update\s+(?:the\s+)?(?:task|ticket|issue)|close\s+(?:the\s+)?(?:task|ticket|issue))|커밋|병합|머지|배포|릴리스|릴리즈|(?:변경|코드|작업)\s*정리|설치\s*대기|일감\s*(?:갱신|업데이트|완료)|(?:^|\s)보고|(?:결과|작업|완료)\s*보고|마무리|푸시|コミット|マージ|リリース|デプロイ|プッシュ|整理|報告|仕上げ|公開|提交|合并|发布|部署|推送|清理|报告|收尾";
/// List separators that make a step compound.
const SEPARATORS: &str = r"[·•,，、;；/→&+]|->|\s(?:and|then)\s|\s및\s|그리고|然后|并且|そして";

static PATTERNS: LazyLock<[(StepKind, Regex); 4]> = LazyLock::new(|| {
    [
        (StepKind::Analyze, Regex::new(ANALYZE).expect("analyze keywords")),
        (StepKind::Work, Regex::new(WORK).expect("work keywords")),
        (StepKind::Verify, Regex::new(VERIFY).expect("verify keywords")),
        (StepKind::Finish, Regex::new(FINISH).expect("finish keywords")),
    ]
});
static SEPARATOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(SEPARATORS).expect("step separators"));

/// Hangul or kana: a language that puts the verb last.
fn verb_final(text: &str) -> bool {
    text.chars().any(|c| matches!(c as u32, 0xAC00..=0xD7A3 | 0x1100..=0x11FF | 0x3130..=0x318F | 0x3040..=0x30FF))
}

/// The kind one part of a step names, if any.
fn part_kind(part: &str) -> Option<StepKind> {
    let last = verb_final(part);
    let mut best: Option<(usize, StepKind)> = None;
    for (kind, pattern) in PATTERNS.iter() {
        let position =
            if last { pattern.find_iter(part).last() } else { pattern.find(part) }.map(|m| if last { m.end() } else { m.start() });
        let Some(position) = position else { continue };
        // Kinds come in pipeline order, so on a tie the later kind replaces the earlier one.
        let better = match best {
            None => true,
            Some((at, _)) if last => position >= at,
            Some((at, _)) => position <= at,
        };
        if better {
            best = Some((position, *kind));
        }
    }
    best.map(|(_, kind)| kind)
}

/// The kind of a step from its text (see the module docs); `Work` when nothing matches.
pub fn step_kind(text: &str) -> StepKind {
    let lower = text.to_lowercase();
    let kinds: Vec<StepKind> = SEPARATOR.split(&lower).filter_map(part_kind).collect();
    match kinds.len() {
        0 => StepKind::Work,
        1 => kinds[0],
        _ => kinds.into_iter().max().unwrap_or(StepKind::Work),
    }
}
