//! Pure-logic voice-follow alignment engine for the desktop Presenter window
//! (no GPUI or OS dependency; fully unit-tested).
//!
//! Maps live streaming ASR transcripts onto the active step's speaker notes using:
//! - Bilingual tokenization (per-character CJK with Pinyin + fuzzy phonetic normalization,
//!   and per-word ASCII alphanumeric tokens).
//! - Monotonic forward-only local sliding-window alignment with distance penalty so repeated
//!   words elsewhere in the script never hijack the cursor.
//! - Auto-advance triggers when the speaker finishes the final phrase of the current step or
//!   starts reading the opening phrase of the next step.

use std::ops::Range;

use pinyin::ToPinyin;

use crate::i18n::Lang;
use crate::model::VoiceLocale;

/// Delay (seconds) after reaching the final token of a step before auto-advancing,
/// giving the speaker a natural breath before the canvas transitions.
pub const VOICE_TAIL_ADVANCE_DELAY_SECS: f64 = 0.55;
/// Cooldown (seconds) immediately after a step transition so residual transcript tails
/// from the previous step never trigger a double advance.
pub const VOICE_STEP_COOLDOWN_SECS: f64 = 0.45;
/// Target vertical anchor ratio inside the notes viewport (`0.32` keeps the spoken line in
/// the upper third while showing ~2/3 upcoming script below).
pub const VOICE_READ_ANCHOR_RATIO: f32 = 0.32;

/// Single normalized token extracted from a script or live speech transcript.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptToken {
    /// Exact UTF-8 byte range inside the original script string.
    pub byte_range: Range<usize>,
    /// Lowercased raw token text (single CJK char or ASCII word).
    pub raw_lower: String,
    /// Primary phonetic key (plain Pinyin for CJK; lowercased word for ASCII).
    pub phonetic: String,
    /// Fuzzy phonetic key absorbing common Mandarin near-homophones (retroflex / nasal pairs).
    pub fuzzy_phonetic: String,
    /// `true` for CJK ideographs; `false` for ASCII alphanumeric words.
    pub is_cjk: bool,
}

/// Visual highlight state derived from the voice-follow cursor for rendering speaker notes.
#[derive(Debug, Clone, PartialEq)]
pub struct VoiceHighlight {
    /// Byte offset (`0..=note.len()`) up to which the speaker has finished reading.
    pub read_end_byte: usize,
    /// Byte range of the most recently matched anchor phrase (1–2 tokens) for subtle accent focus.
    pub active_range: Option<Range<usize>>,
    /// Normalized reading progress (`0.0..=1.0`) across the current step's speaker notes.
    pub progress: f32,
}

/// Outcome returned by [`VoiceFollower::feed_transcript`] and [`VoiceFollower::poll_auto_advance`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VoiceFollowUpdate {
    /// `true` when the reading cursor moved (advanced forward or rewound on re-read)
    /// and the UI should repaint / smoothly scroll to follow.
    pub cursor_moved: bool,
    /// `true` when the speaker explicitly re-read an earlier phrase and the cursor jumped back.
    pub cursor_rewound: bool,
    /// `true` when the speaker finished the current step (or started reading the next step)
    /// and the host presentation should advance to the next step.
    pub should_advance_step: bool,
}

/// Pure stateful voice-to-script alignment engine for a single active presentation step.
#[derive(Debug, Clone)]
pub struct VoiceFollower {
    note_len: usize,
    tokens: Vec<ScriptToken>,
    next_tokens: Vec<ScriptToken>,
    cursor: usize,
    miss_streak: usize,
    last_spoken_len: usize,
    pending_rewind: Option<usize>,
    tail_reached_at: Option<f64>,
    cooldown_until: f64,
    advance_emitted: bool,
}

impl Default for VoiceFollower {
    fn default() -> Self {
        Self::new("", None, 0.0)
    }
}

impl VoiceFollower {
    /// Construct a fresh follower bound to `note` (and optional `next_note` preview for seamless
    /// cross-step handoff when the speaker begins reading the next card early).
    pub fn new(note: &str, next_note: Option<&str>, now_secs: f64) -> Self {
        let mut follower = Self {
            note_len: 0,
            tokens: Vec::new(),
            next_tokens: Vec::new(),
            cursor: 0,
            miss_streak: 0,
            last_spoken_len: 0,
            pending_rewind: None,
            tail_reached_at: None,
            cooldown_until: 0.0,
            advance_emitted: false,
        };
        follower.reset_for_step(note, next_note, now_secs, false);
        follower
    }

    /// Rebind the follower to a new step's speaker notes, resetting the reading cursor.
    ///
    /// Pass `apply_cooldown = true` after an actual step change to prevent residual transcript
    /// tails from immediately triggering another auto-advance.
    pub fn reset_for_step(
        &mut self,
        note: &str,
        next_note: Option<&str>,
        now_secs: f64,
        apply_cooldown: bool,
    ) {
        self.note_len = note.len();
        self.tokens = tokenize_script(note);
        self.next_tokens = next_note
            .map(|n| tokenize_script(n).into_iter().take(20).collect())
            .unwrap_or_default();
        self.cursor = 0;
        self.miss_streak = 0;
        self.last_spoken_len = 0;
        self.pending_rewind = None;
        self.tail_reached_at = None;
        self.cooldown_until = if apply_cooldown {
            now_secs + VOICE_STEP_COOLDOWN_SECS
        } else {
            0.0
        };
        self.advance_emitted = false;
    }

    /// Update the active note text in place (e.g. after live inline editing) while preserving
    /// reading progress clamped safely within the new token count.
    pub fn sync_note_preserving_cursor(&mut self, note: &str, next_note: Option<&str>) {
        self.note_len = note.len();
        self.tokens = tokenize_script(note);
        self.next_tokens = next_note
            .map(|n| tokenize_script(n).into_iter().take(20).collect())
            .unwrap_or_default();
        self.cursor = self.cursor.min(self.tokens.len());
        self.pending_rewind = None;
        if self.cursor < self.tokens.len().saturating_sub(1) {
            self.tail_reached_at = None;
            self.advance_emitted = false;
        }
    }

    /// Manually reposition the reading cursor to the first token at or after `byte_offset`
    /// (for example when the presenter clicks a line in the prompter to re-read from there).
    ///
    /// Passing `0` resets the step back to the very beginning.
    pub fn seek_to_byte_offset(&mut self, byte_offset: usize, now_secs: f64) {
        let target_cursor = self
            .tokens
            .iter()
            .position(|tok| tok.byte_range.start >= byte_offset)
            .unwrap_or(self.tokens.len());
        self.cursor = target_cursor;
        self.miss_streak = 0;
        self.last_spoken_len = 0;
        self.pending_rewind = None;
        self.tail_reached_at = None;
        self.advance_emitted = false;
        self.cooldown_until = now_secs + VOICE_STEP_COOLDOWN_SECS;
    }

    /// Current matched token count (`0..=self.token_count()`).
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Total matchable tokens in the current step's speaker notes.
    pub fn token_count(&self) -> usize {
        self.tokens.len()
    }

    /// Current visual highlight ranges and normalized progress for rendering.
    pub fn highlight(&self) -> VoiceHighlight {
        if self.tokens.is_empty() || self.cursor == 0 {
            return VoiceHighlight {
                read_end_byte: 0,
                active_range: None,
                progress: 0.0,
            };
        }
        let clamped = self.cursor.min(self.tokens.len());
        let last_tok = &self.tokens[clamped - 1];
        let read_end_byte = last_tok.byte_range.end.min(self.note_len);
        // Highlight the last 1–2 matched tokens as the live spoken anchor.
        let active_start_idx = clamped.saturating_sub(if last_tok.is_cjk { 2 } else { 1 });
        let active_start = self.tokens[active_start_idx].byte_range.start;
        let progress = (clamped as f32 / self.tokens.len() as f32).clamp(0.0, 1.0);
        VoiceHighlight {
            read_end_byte,
            active_range: Some(active_start..read_end_byte),
            progress,
        }
    }

    /// Feed a live partial or final ASR transcript string into the matcher.
    pub fn feed_transcript(
        &mut self,
        transcript: &str,
        now_secs: f64,
        auto_advance_enabled: bool,
    ) -> VoiceFollowUpdate {
        let spoken_all = tokenize_script(transcript);
        if spoken_all.is_empty() {
            return VoiceFollowUpdate::default();
        }
        // Apple's streaming Chinese recognizer frequently retracts 1–3 trailing characters while
        // revising a phrase; ignore minor length drops for backward-rewind detection.
        let is_minor_tail_retraction = spoken_all.len() < self.last_spoken_len
            && self.last_spoken_len - spoken_all.len() <= 3;
        self.last_spoken_len = spoken_all.len();

        let tail_start = spoken_all.len().saturating_sub(12);
        let spoken_tail = &spoken_all[tail_start..];

        let mut update = VoiceFollowUpdate::default();

        // 1. Prefer advancing forward within the active step's notes.
        let mut matched_forward = false;
        if !self.tokens.is_empty() && self.cursor < self.tokens.len() {
            let window_ahead = if self.miss_streak >= 3 { 100 } else { 36 };
            if let Some(next_cursor) =
                match_tail_in_script(&self.tokens, self.cursor, spoken_tail, window_ahead)
            {
                self.cursor = next_cursor;
                self.miss_streak = 0;
                self.pending_rewind = None;
                update.cursor_moved = true;
                matched_forward = true;

                // Record when the speaker reaches the final word/character of the step.
                if self.is_at_step_tail() && self.tail_reached_at.is_none() {
                    self.tail_reached_at = Some(now_secs);
                }
            }
        }

        // 2. If forward alignment did not match, check whether the speaker deliberately restarted
        //    an earlier sentence / opening phrase (guarded against 1–3 token streaming jitter).
        if !matched_forward && !is_minor_tail_retraction && !self.tokens.is_empty() && self.cursor >= 6
        {
            let in_tail_countdown = self.tail_reached_at.is_some();
            if let Some((rewind_cursor, matched, avg_sim)) = match_tail_backward_rewind(
                &self.tokens,
                self.cursor,
                spoken_tail,
                in_tail_countdown,
            ) {
                let strong_single_shot = matched >= 5 && avg_sim >= 0.88;
                let confirmed_consecutive = self
                    .pending_rewind
                    .is_some_and(|prev| rewind_cursor >= prev && rewind_cursor <= prev + 3);
                if strong_single_shot || confirmed_consecutive {
                    self.cursor = rewind_cursor;
                    self.miss_streak = 0;
                    self.pending_rewind = None;
                    self.tail_reached_at = None;
                    self.advance_emitted = false;
                    update.cursor_moved = true;
                    update.cursor_rewound = true;
                    return update;
                }
                self.pending_rewind = Some(rewind_cursor);
            } else {
                self.pending_rewind = None;
            }
            self.miss_streak = self.miss_streak.saturating_add(1);
        } else if !matched_forward {
            if !is_minor_tail_retraction {
                self.pending_rewind = None;
            }
            self.miss_streak = self.miss_streak.saturating_add(1);
        }

        // 2. Check cross-step handoff when the speaker begins reading the next card's opening.
        if auto_advance_enabled
            && !self.advance_emitted
            && now_secs >= self.cooldown_until
            && !self.next_tokens.is_empty()
            && self.eligible_for_next_card_jump()
            && matches_next_step_opening(&self.next_tokens, spoken_tail)
        {
            self.advance_emitted = true;
            update.should_advance_step = true;
            return update;
        }

        // 3. Check tail completion delay right away if we were already parked at the end.
        if auto_advance_enabled && self.poll_tail_advance(now_secs) {
            update.should_advance_step = true;
        }

        update
    }

    /// Poll time-based end-of-note auto-advance (call periodically from the UI tick/frame loop
    /// so finishing the final sentence triggers even when the speaker falls silent afterwards).
    pub fn poll_auto_advance(&mut self, now_secs: f64, auto_advance_enabled: bool) -> bool {
        if !auto_advance_enabled {
            return false;
        }
        self.poll_tail_advance(now_secs)
    }

    fn is_at_step_tail(&self) -> bool {
        let len = self.tokens.len();
        len >= 3 && self.cursor >= len.saturating_sub(1)
    }

    fn eligible_for_next_card_jump(&self) -> bool {
        let len = self.tokens.len();
        if len == 0 {
            return true;
        }
        self.cursor * 100 >= len * 65
    }

    fn poll_tail_advance(&mut self, now_secs: f64) -> bool {
        if self.advance_emitted || now_secs < self.cooldown_until || !self.is_at_step_tail() {
            return false;
        }
        let Some(reached_at) = self.tail_reached_at else {
            return false;
        };
        if now_secs - reached_at >= VOICE_TAIL_ADVANCE_DELAY_SECS {
            self.advance_emitted = true;
            true
        } else {
            false
        }
    }
}

/// Resolve the effective BCP-47 speech locale (`"zh-CN"` or `"en-US"`) from user preference,
/// active speaker-note script distribution, and fallback UI language.
pub fn resolve_voice_locale(pref: VoiceLocale, note: &str, ui_lang: Lang) -> &'static str {
    if let Some(explicit) = pref.explicit_bcp47() {
        return explicit;
    }
    let mut cjk_chars = 0usize;
    let mut ascii_letters = 0usize;
    for ch in note.chars() {
        if is_cjk_char(ch) {
            cjk_chars += 1;
        } else if ch.is_ascii_alphabetic() {
            ascii_letters += 1;
        }
    }
    if cjk_chars >= 2 || (cjk_chars > 0 && cjk_chars * 3 >= ascii_letters) {
        "zh-CN"
    } else if ascii_letters >= 6 && cjk_chars == 0 {
        "en-US"
    } else {
        match ui_lang {
            Lang::Zh => "zh-CN",
            Lang::En => "en-US",
        }
    }
}

/// Compute the ideal GPUI scroll `offset_y` (`-max_offset_y..=0.0`) that keeps the active reading
/// position around [`VOICE_READ_ANCHOR_RATIO`] of the notes viewport height.
pub fn compute_voice_target_scroll_y(progress: f32, max_offset_y: f32, viewport_h: f32) -> f32 {
    if max_offset_y <= 0.5 {
        return 0.0;
    }
    let p = progress.clamp(0.0, 1.0);
    let vp_h = viewport_h.max(40.0);
    let content_h = max_offset_y + vp_h;
    let cursor_y = p * content_h;
    let anchor_y = vp_h * VOICE_READ_ANCHOR_RATIO;
    -((cursor_y - anchor_y).clamp(0.0, max_offset_y))
}

/// Smoothly damp the scroll offset toward `target_y`.
///
/// Returns `(next_offset_y, still_moving)`.
pub fn smooth_follow_scroll(
    current_offset_y: f32,
    target_offset_y: f32,
    max_offset_y: f32,
    dt_secs: f32,
) -> (f32, bool) {
    if max_offset_y <= 0.5 {
        return (0.0, false);
    }
    let target = target_offset_y.clamp(-max_offset_y, 0.0);
    let diff = target - current_offset_y;
    if diff.abs() <= 0.5 {
        return (target, false);
    }
    let dt = dt_secs.clamp(0.0, 0.1);
    let alpha = 1.0 - (-8.0 * dt).exp();
    let next = (current_offset_y + diff * alpha).clamp(-max_offset_y, 0.0);
    let still_moving = (target - next).abs() > 0.5;
    (next, still_moving)
}

/// Extract deduplicated ASCII terms and short phrases from speaker notes to feed into
/// Apple Speech `contextualStrings`, boosting recognition accuracy for domain terms
/// (e.g. `Telluma`, `GPUI`, `macOS`, product names).
pub fn extract_contextual_hints(note: &str) -> Vec<String> {
    let mut hints = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for raw_word in note.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_')) {
        let word = raw_word.trim_matches(|c: char| c == '-' || c == '_');
        if word.len() < 3 || word.len() > 28 || word.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let lower = word.to_ascii_lowercase();
        if seen.insert(lower) {
            hints.push(word.to_string());
            if hints.len() >= 32 {
                break;
            }
        }
    }
    hints
}

/// Split `text` into normalized CJK-char / ASCII-word tokens preserving exact UTF-8 byte ranges.
pub fn tokenize_script(text: &str) -> Vec<ScriptToken> {
    let mut tokens = Vec::new();
    let mut word_start: Option<usize> = None;

    for (idx, ch) in text.char_indices() {
        if is_cjk_char(ch) {
            if let Some(start) = word_start.take() {
                push_ascii_token(&mut tokens, text, start..idx);
            }
            let end = idx + ch.len_utf8();
            let raw_lower = ch.to_string();
            let phonetic = ch
                .to_pinyin()
                .map(|p| p.plain().to_string())
                .unwrap_or_else(|| raw_lower.clone());
            let fuzzy_phonetic = normalize_fuzzy_pinyin(&phonetic);
            tokens.push(ScriptToken {
                byte_range: idx..end,
                raw_lower,
                phonetic,
                fuzzy_phonetic,
                is_cjk: true,
            });
        } else if ch.is_ascii_alphanumeric() {
            if word_start.is_none() {
                word_start = Some(idx);
            }
        } else if ch == '\'' && word_start.is_some() {
            // Keep English contractions like "don't" or "we're" attached as one word token.
        } else if let Some(start) = word_start.take() {
            push_ascii_token(&mut tokens, text, start..idx);
        }
    }
    if let Some(start) = word_start {
        push_ascii_token(&mut tokens, text, start..text.len());
    }
    tokens
}

fn push_ascii_token(tokens: &mut Vec<ScriptToken>, text: &str, range: Range<usize>) {
    let slice = &text[range.clone()];
    let cleaned: String = slice
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if cleaned.is_empty() {
        return;
    }
    tokens.push(ScriptToken {
        byte_range: range,
        raw_lower: cleaned.clone(),
        phonetic: cleaned.clone(),
        fuzzy_phonetic: cleaned,
        is_cjk: false,
    });
}

fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0xF900..=0xFAFF
    )
}

/// Normalize frequent Mandarin near-homophone distinctions (`zh/z`, `ch/c`, `sh/s`, `ing/in`,
/// `eng/en`, `ang/an`) so offline speech recognition inaccuracies still align smoothly.
fn normalize_fuzzy_pinyin(py: &str) -> String {
    let s = if let Some(rest) = py.strip_prefix("zh") {
        format!("z{rest}")
    } else if let Some(rest) = py.strip_prefix("ch") {
        format!("c{rest}")
    } else if let Some(rest) = py.strip_prefix("sh") {
        format!("s{rest}")
    } else {
        py.to_string()
    };
    if let Some(stem) = s.strip_suffix("ing") {
        format!("{stem}in")
    } else if let Some(stem) = s.strip_suffix("eng") {
        format!("{stem}en")
    } else if let Some(stem) = s.strip_suffix("ang") {
        format!("{stem}an")
    } else {
        s
    }
}

fn token_similarity(a: &ScriptToken, b: &ScriptToken) -> f32 {
    if a.raw_lower == b.raw_lower {
        return 1.0;
    }
    if a.is_cjk && b.is_cjk {
        if a.phonetic == b.phonetic {
            return 0.92;
        }
        if a.fuzzy_phonetic == b.fuzzy_phonetic {
            return 0.80;
        }
        return 0.0;
    }
    if !a.is_cjk && !b.is_cjk {
        let len_a = a.raw_lower.len();
        let len_b = b.raw_lower.len();
        let max_len = len_a.max(len_b);
        let min_len = len_a.min(len_b);
        if max_len >= 4 {
            // Prefix match handles common English inflections (e.g. "card" vs "cards").
            if min_len >= 3
                && (a.raw_lower.starts_with(&b.raw_lower) || b.raw_lower.starts_with(&a.raw_lower))
                && (min_len as f32 / max_len as f32) >= 0.72
            {
                return 0.84;
            }
            let dist = ascii_levenshtein(&a.raw_lower, &b.raw_lower);
            if dist <= 1 {
                return 0.82;
            }
            if max_len >= 6 && dist <= 2 {
                return 0.72;
            }
        }
    }
    0.0
}

fn ascii_levenshtein(a: &str, b: &str) -> usize {
    let a_bytes = a.as_bytes();
    let b_bytes = b.as_bytes();
    if a_bytes.is_empty() {
        return b_bytes.len();
    }
    if b_bytes.is_empty() {
        return a_bytes.len();
    }
    let mut prev: Vec<usize> = (0..=b_bytes.len()).collect();
    let mut curr = vec![0usize; b_bytes.len() + 1];
    for (i, &ca) in a_bytes.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &cb) in b_bytes.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b_bytes.len()]
}

/// Align the trailing spoken tokens against `script[cursor..cursor + window_ahead]` and return
/// the highest-confidence forward cursor position (`> cursor`).
fn match_tail_in_script(
    script: &[ScriptToken],
    cursor: usize,
    spoken_tail: &[ScriptToken],
    window_ahead: usize,
) -> Option<usize> {
    if script.is_empty() || spoken_tail.is_empty() || cursor >= script.len() {
        return None;
    }

    let max_end = (cursor + window_ahead).min(script.len());
    let mut best: Option<(f32, usize)> = None;

    // Try anchoring on the very latest spoken token first, and also allow 1-token trailing ASR
    // jitter (e.g. a trailing filler word or half-formed syllable).
    let max_trim = usize::from(spoken_tail.len() >= 4);
    for trim in 0..=max_trim {
        let active_spoken = &spoken_tail[..spoken_tail.len() - trim];
        let last_spoken = active_spoken.last()?;

        for end in (cursor + 1)..=max_end {
            let anchor_sim = token_similarity(&script[end - 1], last_spoken);
            if anchor_sim < 0.78 {
                continue;
            }

            let (matched, sim_sum) = backward_fuzzy_match(script, end, active_spoken);
            let avg_sim = sim_sum / matched as f32;
            let jump = end - cursor;

            let min_matches = if end == script.len() && jump <= 2 {
                1
            } else if jump <= 6 {
                2
            } else if jump <= 24 {
                3
            } else {
                4
            };
            let min_avg = if end == script.len() && jump <= 2 && matched == 1 {
                0.90
            } else if jump <= 6 {
                0.78
            } else if jump <= 24 {
                0.82
            } else {
                0.85
            };

            if matched < min_matches || avg_sim < min_avg {
                continue;
            }

            let trim_penalty = if trim == 0 { 0.0 } else { 0.15 };
            let score = sim_sum - 0.045 * (jump as f32) - trim_penalty;
            if best.is_none_or(|(best_score, _)| score > best_score) {
                best = Some((score, end));
            }
        }
    }

    best.map(|(_, end)| end)
}

/// Detect when the presenter intentionally jumps back to re-read an earlier phrase or restart
/// the current card's script.
///
/// Requires a backward delta of at least `5` tokens so 1–3 token streaming ASR tail retractions
/// never cause cursor flicker, plus higher match thresholds while in tail auto-advance countdown.
///
/// Returns `Some((rewind_end, matched_count, avg_similarity))`.
fn match_tail_backward_rewind(
    script: &[ScriptToken],
    cursor: usize,
    spoken_tail: &[ScriptToken],
    in_tail_countdown: bool,
) -> Option<(usize, usize, f32)> {
    let min_matches = if in_tail_countdown { 4 } else { 3 };
    let min_avg = if in_tail_countdown { 0.88 } else { 0.85 };
    if cursor < 6 || spoken_tail.len() < min_matches {
        return None;
    }
    let last_spoken = spoken_tail.last()?;
    let max_end = cursor.saturating_sub(5);
    if max_end < min_matches {
        return None;
    }
    let mut best: Option<(f32, usize, usize, f32)> = None;

    for end in min_matches..=max_end {
        let anchor_sim = token_similarity(&script[end - 1], last_spoken);
        if anchor_sim < 0.82 {
            continue;
        }
        let (matched, sim_sum) = backward_fuzzy_match(script, end, spoken_tail);
        let avg_sim = sim_sum / matched as f32;
        if matched < min_matches || avg_sim < min_avg {
            continue;
        }
        // Slightly prefer higher match length, with a gentle tie-breaker favoring closer re-reads.
        let dist = (cursor - end) as f32;
        let score = sim_sum - 0.01 * dist;
        if best.is_none_or(|(best_score, _, _, _)| score > best_score) {
            best = Some((score, end, matched, avg_sim));
        }
    }

    best.map(|(_, end, matched, avg_sim)| (end, matched, avg_sim))
}

/// Walk backwards from `(script[end - 1], spoken.last())` allowing up to 1 skipped token on
/// either side (absorbing occasional stutters, filler words, or dropped ASR syllables).
///
/// Returns `(matched_count, similarity_sum)` with `matched_count >= 1`.
fn backward_fuzzy_match(
    script: &[ScriptToken],
    end: usize,
    spoken: &[ScriptToken],
) -> (usize, f32) {
    let mut si = end - 1;
    let mut ti = spoken.len() - 1;
    let mut matched = 1usize;
    let mut sim_sum = token_similarity(&script[si], &spoken[ti]);
    let mut skips_left = 2usize;

    while si > 0 && ti > 0 && matched < 8 {
        let direct = token_similarity(&script[si - 1], &spoken[ti - 1]);
        if direct >= 0.72 {
            si -= 1;
            ti -= 1;
            matched += 1;
            sim_sum += direct;
            continue;
        }
        if skips_left == 0 {
            break;
        }
        // Skip one spoken filler token (`ti - 2`).
        let skip_spoken = if ti >= 2 {
            token_similarity(&script[si - 1], &spoken[ti - 2])
        } else {
            0.0
        };
        // Skip one dropped script token (`si - 2`).
        let skip_script = if si >= 2 {
            token_similarity(&script[si - 2], &spoken[ti - 1])
        } else {
            0.0
        };
        if skip_spoken >= 0.80 && skip_spoken >= skip_script {
            si -= 1;
            ti -= 2;
            matched += 1;
            sim_sum += skip_spoken;
            skips_left -= 1;
        } else if skip_script >= 0.80 {
            si -= 2;
            ti -= 1;
            matched += 1;
            sim_sum += skip_script;
            skips_left -= 1;
        } else {
            break;
        }
    }

    (matched, sim_sum)
}

/// Detect whether `spoken_tail` clearly matches the opening phrase of the next step's notes.
fn matches_next_step_opening(next_tokens: &[ScriptToken], spoken_tail: &[ScriptToken]) -> bool {
    if next_tokens.len() < 3 || spoken_tail.len() < 3 {
        return false;
    }
    let last_spoken = &spoken_tail[spoken_tail.len() - 1];
    let limit = next_tokens.len().min(16);
    for end in 3..=limit {
        if token_similarity(&next_tokens[end - 1], last_spoken) < 0.80 {
            continue;
        }
        let (matched, sim_sum) = backward_fuzzy_match(next_tokens, end, spoken_tail);
        if matched >= 3 && (sim_sum / matched as f32) >= 0.84 {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizes_bilingual_script_with_exact_byte_ranges() {
        let script = "今天我们来看 Telluma 的 16:9 演示模式！";
        let tokens = tokenize_script(script);
        assert_eq!(tokens.len(), 14);
        assert_eq!(&script[tokens[0].byte_range.clone()], "今");
        assert_eq!(tokens[0].phonetic, "jin");
        assert_eq!(&script[tokens[6].byte_range.clone()], "Telluma");
        assert_eq!(tokens[6].raw_lower, "telluma");
        assert_eq!(&script[tokens[8].byte_range.clone()], "16");
        assert_eq!(&script[tokens[9].byte_range.clone()], "9");
        assert_eq!(&script[tokens[13].byte_range.clone()], "式");
    }

    #[test]
    fn tracks_chinese_speech_with_homophones_and_punctuation_jitter() {
        let note = "大家好，今天我们来演示提词器的语音跟随功能，它可以自动滚动并且翻页。";
        let mut vf = VoiceFollower::new(note, None, 0.0);

        // Partial 1: exact match at beginning.
        let u1 = vf.feed_transcript("大家好今天", 0.5, true);
        assert!(u1.cursor_moved);
        assert!(!u1.cursor_rewound);
        assert!(!u1.should_advance_step);
        assert_eq!(vf.cursor(), 5);

        // Partial 2: ASR inserts punctuation & outputs homophone "题词气" instead of "提词器".
        let u2 = vf.feed_transcript("大家好，今天我们来演示题词气的语音", 1.5, true);
        assert!(u2.cursor_moved);
        let hl = vf.highlight();
        assert_eq!(&note[..hl.read_end_byte], "大家好，今天我们来演示提词器的语音");

        // Off-script improvisation must NOT move cursor backward or jump randomly.
        let cursor_before = vf.cursor();
        let u3 = vf.feed_transcript("对了顺便提一句这里麦克风离我比较近", 2.5, true);
        assert!(!u3.cursor_moved);
        assert_eq!(vf.cursor(), cursor_before);

        // Speaker returns to the end of the note.
        let u4 = vf.feed_transcript("它可以自动滚动并且翻页", 3.5, true);
        assert!(u4.cursor_moved);
        assert_eq!(vf.cursor(), vf.token_count());
        assert!(!u4.should_advance_step);

        // After the natural tail pause, auto-advance fires once.
        assert!(!vf.poll_auto_advance(3.8, true));
        assert!(vf.poll_auto_advance(4.2, true));
        assert!(!vf.poll_auto_advance(5.0, true));
    }

    #[test]
    fn automatically_rewinds_when_speaker_rereads_earlier_phrase_and_cancels_pending_advance() {
        let note = "大家好，今天我们来演示提词器的语音跟随功能，它可以自动滚动并且翻页。";
        let mut vf = VoiceFollower::new(note, None, 0.0);

        // Speaker reads all the way to the end, arming the tail auto-advance delay.
        let u1 = vf.feed_transcript("大家好今天我们来演示提词器的语音跟随功能", 1.0, true);
        assert!(u1.cursor_moved);
        let u2 = vf.feed_transcript("它可以自动滚动并且翻页", 2.0, true);
        assert!(u2.cursor_moved);
        assert_eq!(vf.cursor(), vf.token_count());

        // Before the 0.55s advance fires, speaker decides to re-take from the opening!
        let u3 = vf.feed_transcript("大家好今天我们", 2.3, true);
        assert!(u3.cursor_moved);
        assert!(u3.cursor_rewound);
        assert!(!u3.should_advance_step);
        assert_eq!(vf.cursor(), 7);

        // Pending auto-advance must have been cancelled cleanly.
        assert!(!vf.poll_auto_advance(4.0, true));

        // Continuing forward after rewind works seamlessly.
        let u4 = vf.feed_transcript("大家好今天我们来演示提词器", 3.0, true);
        assert!(u4.cursor_moved);
        assert!(!u4.cursor_rewound);
        assert!(vf.cursor() > 7);
    }

    #[test]
    fn manual_seek_to_byte_offset_repositions_cursor_cleanly() {
        let note = "第一行开场介绍\n第二行核心亮点\n第三行结尾总结";
        let mut vf = VoiceFollower::new(note, None, 0.0);

        vf.feed_transcript("第一行开场介绍第二行核心亮点", 1.0, true);
        assert_eq!(vf.cursor(), 14);

        // Clicking line 2 positions cursor right at the start of line 2 (7 tokens read).
        let line2_start = note.find("第二行").unwrap();
        vf.seek_to_byte_offset(line2_start, 2.0);
        assert_eq!(vf.cursor(), 7);
        assert_eq!(&note[..vf.highlight().read_end_byte], "第一行开场介绍");

        // Clicking line 1 (offset 0) resets reading progress to 0.
        vf.seek_to_byte_offset(0, 3.0);
        assert_eq!(vf.cursor(), 0);
        assert_eq!(vf.highlight().read_end_byte, 0);
        assert_eq!(vf.highlight().progress, 0.0);
    }

    #[test]
    fn tracks_english_script_with_minor_stutters_and_inflections() {
        let note = "Welcome everyone. Today we will explore infinite canvas storytelling with live voice tracking.";
        let mut vf = VoiceFollower::new(note, None, 0.0);

        let u1 = vf.feed_transcript("welcome everyone today", 0.5, true);
        assert!(u1.cursor_moved);
        assert_eq!(vf.cursor(), 3);

        // Filler word "uh" and minor inflection "exploring" -> "explore".
        let u2 = vf.feed_transcript("we uh will exploring infinite canvas", 1.5, true);
        assert!(u2.cursor_moved);
        assert_eq!(vf.cursor(), 8);
    }

    #[test]
    fn distance_penalty_prevents_jumping_to_far_duplicate_words() {
        let note = "第一部分介绍架构，然后讲解渲染，最后总结架构的优势。";
        let mut vf = VoiceFollower::new(note, None, 0.0);

        let u1 = vf.feed_transcript("第一部分介绍架构", 0.5, true);
        assert!(u1.cursor_moved);
        // Should land on the first "架构" (index 8), never jumping to the second "架构" near the end.
        assert_eq!(vf.cursor(), 8);
    }

    #[test]
    fn next_step_opening_triggers_seamless_advance_when_near_end() {
        let cur = "这一页的核心结论是架构非常轻量并且易于维护。";
        let next = "接下来我们看看第二部分的性能基准测试。";
        let mut vf = VoiceFollower::new(cur, Some(next), 0.0);

        // Read most of current step (>= 65%).
        let u1 = vf.feed_transcript("这一页的核心结论是架构非常轻量", 1.0, true);
        assert!(u1.cursor_moved);
        assert!(!u1.should_advance_step);

        // Speaker moves right into the next card's opening phrase.
        let u2 = vf.feed_transcript("接下来我们看看第二部分", 2.0, true);
        assert!(u2.should_advance_step);
    }

    #[test]
    fn auto_advance_respects_disabled_flag_and_step_cooldown() {
        let note = "简短测试语音翻页";
        let mut vf = VoiceFollower::new(note, None, 0.0);
        vf.reset_for_step(note, None, 10.0, true);
        vf.feed_transcript("简短测试语音翻页", 10.1, false);
        assert!(!vf.poll_auto_advance(12.0, false));
        // Even if enabled later, still respects cooldown until 10.45s and tail delay 0.55s.
        assert!(!vf.poll_auto_advance(10.3, true));
        assert!(vf.poll_auto_advance(10.7, true));
    }

    #[test]
    fn resolves_voice_locale_from_preference_script_and_ui_lang() {
        assert_eq!(
            resolve_voice_locale(VoiceLocale::ZhCn, "English only text", Lang::En),
            "zh-CN"
        );
        assert_eq!(
            resolve_voice_locale(VoiceLocale::EnUs, "中文演讲备注", Lang::Zh),
            "en-US"
        );
        assert_eq!(
            resolve_voice_locale(VoiceLocale::Auto, "今天聊聊 Telluma 架构", Lang::En),
            "zh-CN"
        );
        assert_eq!(
            resolve_voice_locale(VoiceLocale::Auto, "Presenting our roadmap today", Lang::Zh),
            "en-US"
        );
        assert_eq!(
            resolve_voice_locale(VoiceLocale::Auto, "", Lang::Zh),
            "zh-CN"
        );
        assert_eq!(
            resolve_voice_locale(VoiceLocale::Auto, "", Lang::En),
            "en-US"
        );
    }

    #[test]
    fn scroll_target_and_smooth_damping_behave_predictably() {
        assert_eq!(compute_voice_target_scroll_y(0.5, 0.0, 200.0), 0.0);
        // At progress=0.0, cursor sits at top (0px < anchor 64px), so scroll stays at 0.
        assert_eq!(compute_voice_target_scroll_y(0.0, 400.0, 200.0), 0.0);
        // At progress=0.5, cursor_y = 300px, anchor = 64px => target = -236px.
        assert!((compute_voice_target_scroll_y(0.5, 400.0, 200.0) - (-236.0)).abs() < 1e-3);
        // At progress=1.0, clamped to -max_offset_y (-400px).
        assert_eq!(compute_voice_target_scroll_y(1.0, 400.0, 200.0), -400.0);

        let (y1, moving1) = smooth_follow_scroll(0.0, -200.0, 400.0, 0.05);
        assert!(y1 < -40.0 && y1 > -200.0);
        assert!(moving1);

        let (y_snap, moving_snap) = smooth_follow_scroll(-199.7, -200.0, 400.0, 0.016);
        assert_eq!(y_snap, -200.0);
        assert!(!moving_snap);
    }

    #[test]
    fn streaming_partial_tail_retraction_never_rewinds_or_cancels_auto_advance() {
        let note = "大家好，今天我们来演示提词器的语音跟随功能，它可以自动滚动并且翻页。";
        let mut vf = VoiceFollower::new(note, None, 0.0);

        // Mid-script: advance to "语音跟随", then ASR briefly retracts the last 2 chars to "语音".
        let u1 = vf.feed_transcript("大家好今天我们来演示提词器的语音跟随", 1.0, true);
        assert!(u1.cursor_moved);
        let mid_cursor = vf.cursor();
        let u_retract = vf.feed_transcript("大家好今天我们来演示提词器的语音", 1.1, true);
        assert!(!u_retract.cursor_moved);
        assert!(!u_retract.cursor_rewound);
        assert_eq!(vf.cursor(), mid_cursor);

        // Tail countdown: reach final char, then ASR briefly retracts last 2 chars ("并且翻页" -> "并且").
        let u2 = vf.feed_transcript("它可以自动滚动并且翻页", 2.0, true);
        assert!(u2.cursor_moved);
        assert_eq!(vf.cursor(), vf.token_count());

        let u_tail_jitter = vf.feed_transcript("它可以自动滚动并且", 2.2, true);
        assert!(!u_tail_jitter.cursor_moved);
        assert!(!u_tail_jitter.cursor_rewound);
        assert_eq!(vf.cursor(), vf.token_count());

        // Tail auto-advance must still fire smoothly after the natural pause.
        assert!(vf.poll_auto_advance(2.65, true));
    }

    #[test]
    fn sync_note_preserving_cursor_clamps_shortened_note_and_keeps_valid_utf8_highlight() {
        let long_note = "大家好，今天我们来演示提词器的语音跟随功能，它可以自动滚动并且翻页。";
        let mut vf = VoiceFollower::new(long_note, None, 0.0);
        vf.feed_transcript("大家好今天我们来演示提词器的语音跟随功能", 1.0, true);
        assert!(vf.cursor() > 12);

        // Live edit shortens the note dramatically below the previous cursor.
        let short_note = "简短讲稿";
        vf.sync_note_preserving_cursor(short_note, None);
        assert_eq!(vf.cursor(), 4);
        let hl = vf.highlight();
        assert!(short_note.is_char_boundary(hl.read_end_byte));
        assert_eq!(hl.read_end_byte, short_note.len());
        if let Some(ar) = hl.active_range {
            assert!(short_note.is_char_boundary(ar.start));
            assert!(short_note.is_char_boundary(ar.end));
            assert!(ar.start < ar.end);
        }

        // Clearing the note entirely must reset highlight cleanly without panic.
        vf.sync_note_preserving_cursor("", None);
        assert_eq!(vf.cursor(), 0);
        assert_eq!(vf.highlight().read_end_byte, 0);
        assert_eq!(vf.highlight().active_range, None);
    }

    #[test]
    fn tokenizes_english_contractions_and_punctuation_only_safely() {
        let contraction_note = "We're sure you don't need extra setup!";
        let tokens = tokenize_script(contraction_note);
        let raw_words: Vec<&str> = tokens.iter().map(|t| t.raw_lower.as_str()).collect();
        assert_eq!(raw_words, vec!["were", "sure", "you", "dont", "need", "extra", "setup"]);
        assert_eq!(&contraction_note[tokens[0].byte_range.clone()], "We're");
        assert_eq!(&contraction_note[tokens[3].byte_range.clone()], "don't");

        assert!(tokenize_script("，。！？… --- () []").is_empty());
        assert!(tokenize_script("   \n\t  ").is_empty());
    }

    #[test]
    fn extracts_deduplicated_contextual_hints_for_speech_recognizer() {
        let hints = extract_contextual_hints(
            "今天用 Telluma 和 GPUI 做 16:9 演示，Telluma 支持 macOS 原生语音。",
        );
        assert_eq!(hints, vec!["Telluma", "GPUI", "macOS"]);
    }
}
