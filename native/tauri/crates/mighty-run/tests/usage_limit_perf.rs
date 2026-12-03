//! Performance & regression tests for MC-224 usage-limit detection fast paths (`mighty-run::failure`).

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use mighty_run::failure;

struct CountingAlloc;

thread_local! {
    static TRACKING: Cell<bool> = const { Cell::new(false) };
    static ALLOC_COUNT: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        TRACKING.with(|on| {
            if on.get() {
                ALLOC_COUNT.with(|c| c.set(c.get() + 1));
            }
        });
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        TRACKING.with(|on| {
            if on.get() {
                ALLOC_COUNT.with(|c| c.set(c.get() + 1));
            }
        });
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

fn count_allocs<R>(f: impl FnOnce() -> R) -> (R, usize) {
    ALLOC_COUNT.with(|c| c.set(0));
    TRACKING.with(|on| on.set(true));
    let out = f();
    TRACKING.with(|on| on.set(false));
    let count = ALLOC_COUNT.with(Cell::get);
    (out, count)
}

#[test]
fn non_matching_stderr_lines_perform_zero_heap_allocations() {
    let huge_noise = "Compiling mighty_workspace_crate v0.1.0 (/Users/dev/project/src/module.rs)\n".repeat(2_000);
    let samples = [
        "Compiling serde v1.0.219",
        "warning: unused variable: `x` in src/main.rs:42:9",
        "Downloading crates ...",
        "   Finished `dev` profile [unoptimized + debuginfo] target(s) in 3.12s",
        "Error: connection reset by peer (os error 54)",
        "정상 실행 로그: 테스트가 통과했습니다 ✅",
        huge_noise.as_str(),
    ];

    for provider in ["claude", "codex", "gemini"] {
        for sample in samples {
            let (result, allocs) = count_allocs(|| failure::usage_limit_text(provider, sample));
            assert!(result.is_none(), "expected None for provider={provider}, sample len={}", sample.len());
            assert_eq!(
                allocs, 0,
                "normal stderr line should take zero-allocation fast path for provider={provider} (got {allocs} allocs)"
            );
        }
    }
}

#[test]
fn false_keyword_hit_allocates_at_most_once_without_double_bounding() {
    // Contains the prefilter stem "limit", so it enters `bounded(text)`, but fails `has_*_usage_limit_phrase`
    // immediately without re-allocating for auth detection or running reset-time regexes.
    let line = "error[E0275]: overflow evaluating the requirement; consider increasing the recursion limit";
    for provider in ["claude", "codex"] {
        let (result, allocs) = count_allocs(|| failure::usage_limit_text(provider, line));
        assert!(result.is_none());
        assert!(allocs <= 1, "expected <= 1 allocation for false-keyword hit on {provider}, got {allocs}");
    }
}

#[test]
fn prefilter_preserves_every_usage_limit_phrase_across_cases_and_unicode() {
    let claude_phrases = [
        "You've hit your limit",
        "HIT YOUR 5-HOUR LIMIT",
        "Hit Your Weekly Limit",
        "hit your session limit",
        "Hit your usage limit",
        "You reached your limit",
        "Reached Your Usage Limit",
        "Usage Limit Reached",
        "session limit reached",
        "You are OUT OF EXTRA USAGE",
        "Extra usage limit reached",
        "Your Credit Balance Is Too Low",
        "Monthly SPENDING CAP exceeded",
        "Plan usage limit exceeded",
        "RATE LIMIT REACHED",
    ];
    for phrase in claude_phrases {
        assert!(
            failure::usage_limit_text("claude", phrase).is_some(),
            "Claude phrase missed after prefilter: {phrase}"
        );
        let padded = format!("안내 🚀 {phrase}");
        assert!(
            failure::usage_limit_text("claude", &padded).is_some(),
            "UTF-8 padded Claude phrase missed: {padded}"
        );
    }

    let codex_phrases = [
        "You have hit your usage limit",
        "REACHED YOUR USAGE LIMIT",
        "Your usage limit has been reached",
        "error: usage_limit_reached",
        "USAGE_LIMIT_EXCEEDED",
        "insufficient_quota",
        "Quota Exceeded",
        "You exceeded your current quota",
        "You are OUT OF CREDITS",
        "Please purchase more credits",
        "Plus Usage Limit reached",
        "Pro usage limit",
        "ChatGPT usage limit",
    ];
    for phrase in codex_phrases {
        assert!(
            failure::usage_limit_text("codex", phrase).is_some(),
            "Codex phrase missed after prefilter: {phrase}"
        );
    }

    let antigravity_phrases = [
        "QUOTA EXCEEDED for model",
        "You have exhausted your quota",
        "You have EXHAUSTED YOUR CAPACITY on this model",
        "Daily quota reached",
        "Usage quota exceeded",
        "Model quota exhausted",
        "Your quota will reset in 2 hours",
        "TerminalQuotaError: stop",
        "RESOURCE_EXHAUSTED: model capacity exceeded",
        "resource_exhausted (reset in 1h)",
    ];
    for phrase in antigravity_phrases {
        assert!(
            failure::usage_limit_text("gemini", phrase).is_some(),
            "Antigravity phrase missed after prefilter: {phrase}"
        );
    }
}

#[test]
fn bounded_utf16_cutoff_and_exclusions_still_hold_after_reordering() {
    // Beyond 16,384 UTF-16 code units: must still be ignored just like original `bounded()`.
    let beyond_ascii = format!("{}You've hit your usage limit", "a".repeat(16_400));
    assert!(failure::usage_limit_text("claude", &beyond_ascii).is_none());

    // Multi-byte UTF-8 (Korean: 3 UTF-8 bytes, 1 UTF-16 unit) just inside the 16,384 UTF-16 boundary must STILL match!
    let inside_korean = format!("{}You've hit your usage limit", "가".repeat(16_300));
    assert!(
        failure::usage_limit_text("claude", &inside_korean).is_some(),
        "phrase within 16,384 UTF-16 units (>16,384 UTF-8 bytes) must still match"
    );

    // Multi-byte UTF-8 just outside the 16,384 UTF-16 boundary must NOT match.
    let outside_korean = format!("{}You've hit your usage limit", "가".repeat(16_400));
    assert!(failure::usage_limit_text("claude", &outside_korean).is_none());

    // Exclusions must still reject matches even when phrase matches first.
    assert!(failure::usage_limit_text("claude", "Bedrock explicit deny: usage limit reached").is_none());
    assert!(failure::usage_limit_text("claude", "Invalid API key — usage limit reached").is_none());
    assert!(failure::usage_limit_text("claude", "Rate limit reached: requests per minute exceeded").is_none());
    assert!(failure::usage_limit_text("codex", "Reconnecting... usage limit reached").is_none());
    assert!(failure::usage_limit_text("codex", "401 Unauthorized: insufficient_quota").is_none());
    assert!(failure::usage_limit_text("gemini", "Please sign in — quota exceeded").is_none());
    assert!(failure::usage_limit_text("gemini", "RESOURCE_EXHAUSTED: temporarily overloaded (capacity)").is_none());
}
