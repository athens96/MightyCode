//! MC-365: an on-demand answer for Jarvis. Normal builds compile only the unsupported stub.
//! Local builds opt in explicitly with MIGHTY_JARVIS_LOCAL_MEDIA=1 at compile time.

#[cfg(mighty_jarvis_local_media)]
mod reader;

// Intentionally no Debug or persistence. Only fields the user can see in the now-playing panel.
#[derive(Default)]
pub struct Playback {
    pub playing: Option<bool>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub app_name: Option<String>,
    pub elapsed_seconds: Option<f64>,
    pub duration_seconds: Option<f64>,
}

/// Called on a blocking worker, never from the UI thread. None means no reader, an empty item means no player.
pub fn now_playing() -> Option<Playback> {
    #[cfg(mighty_jarvis_local_media)]
    return reader::read();
    #[cfg(not(mighty_jarvis_local_media))]
    None
}

#[cfg(any(mighty_jarvis_local_media, test))]
mod fields {
    pub const MAX_LABEL: usize = 200;

    /// A player can send arbitrary text, including the URL or local path in place of a song name.
    pub fn label(input: &str) -> Option<String> {
        let value = input.trim();
        if value.is_empty()
            || input.encode_utf16().count() > MAX_LABEL
            || input.contains(['<', '>', '/', '\\', '@', '\u{2028}', '\u{2029}'])
            || input.chars().any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        {
            return None;
        }
        for word in value.split_whitespace() {
            let lower = word.to_ascii_lowercase();
            if ["www.", "data:", "file:", "javascript:", "https:", "http:"].iter().any(|prefix| lower.starts_with(prefix))
                || (word.contains('?') && word.contains('='))
            {
                return None;
            }
        }
        Some(value.to_owned())
    }

    pub fn duration(seconds: f64) -> Option<f64> {
        // Live players sometimes report a maximum number instead of an unknown duration.
        (seconds > 0.0 && seconds <= u32::MAX as f64).then_some(seconds)
    }

    /// The position is anchored at the last rate change or seek. Never advance a paused reading.
    /// If a playing sample has no usable clock, or would have run past the end, don't invent a time.
    pub fn position(playing: bool, elapsed: f64, rate: Option<f64>, age: Option<f64>, duration: Option<f64>) -> Option<f64> {
        if !elapsed.is_finite() || elapsed < 0.0 {
            return None;
        }
        let current = if playing {
            let speed = rate.filter(|x| *x > 0.0 && x.is_finite())?;
            let age = age.filter(|x| *x >= 0.0 && x.is_finite())?;
            elapsed + age * speed
        } else {
            elapsed
        };
        if !(0.0..=u32::MAX as f64).contains(&current) {
            return None;
        }
        match duration {
            // Allow a sub-second discrepancy between the playback clock and the display.
            Some(end) => (current < end + 1.0).then_some(current.min(end)),
            None => Some(current),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fields::*;

    #[cfg(not(mighty_jarvis_local_media))]
    #[test]
    fn normal_builds_have_no_playback_reader() {
        assert!(super::now_playing().is_none());
    }

    #[test]
    fn the_player_cannot_substitute_a_path_or_markup_for_a_title() {
        assert_eq!(label(" 쿠팡플레이 ").as_deref(), Some("쿠팡플레이"));
        assert_eq!(label("Part 2: Hello").as_deref(), Some("Part 2: Hello"));
        for invalid in [
            "",
            " \t",
            "two\nlines",
            "html <x>",
            "/Users/test/demo.m4a",
            r"C:\secret",
            "https://example.test/abc",
            "www.example.org",
            "file:private",
            "javascript:alert(1)",
            "data:text/plain,hidden",
            "note\u{202e}title",
            "test@example.net",
            &"a".repeat(MAX_LABEL + 1),
        ] {
            assert!(label(invalid).is_none());
        }
    }

    #[test]
    fn position_uses_the_reported_rate_and_stops_advancing_when_paused() {
        let end = Some(120.0);
        let elapsed = position(true, 20.0, Some(1.5), Some(12.0), end).unwrap();
        assert_eq!(elapsed, 38.0);
        assert_eq!(end.map(|duration| duration - elapsed), Some(82.0));
        assert_eq!(position(false, 20.0, Some(1.0), Some(200.0), end), Some(20.0));
        assert_eq!(position(false, 0.0, None, None, None), Some(0.0));
        assert_eq!(position(true, 119.0, Some(1.0), Some(1.2), end), end);
        assert_eq!(position(true, 119.0, Some(1.0), Some(2.0), end), None);
    }

    #[test]
    fn unusable_times_never_turn_into_false_progress() {
        assert_eq!(duration(0.0), None);
        assert_eq!(duration(96.0), Some(96.0));
        assert_eq!(duration(f64::MAX), None);
        assert_eq!(position(false, f64::MAX, None, None, None), None);
        for bad in [-1.0, f64::INFINITY, f64::NAN] {
            assert_eq!(duration(bad), None);
            assert_eq!(position(false, bad, None, None, None), None);
            assert_eq!(position(true, 10.0, Some(bad), Some(1.0), None), None);
            assert_eq!(position(true, 10.0, Some(1.0), Some(bad), None), None);
        }
        assert_eq!(position(true, 10.0, None, Some(2.0), None), None);
        assert_eq!(position(true, 10.0, Some(1.0), None, None), None);
    }
}
