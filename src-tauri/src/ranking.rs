//! Deterministic, transcript-only clip ranking.
//!
//! How it works: candidate windows start at sentence boundaries (plus a
//! candidate at least every ~5s so a long sentence cannot hide a good
//! start), end near the target length at a sentence boundary when one is
//! available, and are scored 0-100 from four transcript signals. The best
//! non-overlapping windows win (greedy by score).
//!
//! Honesty notes (no fake analysis):
//! - There is NO audio-energy/loudness analysis and NO face tracking in
//!   this app. "Retention" is a proxy from speaking pace, punctuation and
//!   pause structure; "clarity" is a proxy from silence gaps and pace
//!   (whisper word confidence is not used).
//! - Scores are a heuristic ranking aid, not a virality prediction.

use crate::models::{Breakdown, Word};

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RankedClip {
    pub start_sec: f64,
    pub end_sec: f64,
    pub score: u32,
    pub breakdown: Breakdown,
    pub title: String,
    pub transcript_text: String,
}

/// Rank the best `clip_count` non-overlapping windows in `words`.
/// `clip_length_sec: None` = auto (35-50s windows, target 42s).
/// Returns clips sorted best-first (rank 1 first). Fewer than
/// `clip_count` clips are returned when the transcript is too short for
/// that many non-overlapping windows - clips are never padded or faked.
pub(crate) fn rank_clips(
    words: &[Word],
    clip_count: u32,
    clip_length_sec: Option<u32>,
) -> Vec<RankedClip> {
    if words.is_empty() || clip_count == 0 {
        return Vec::new();
    }
    let total_start = words.first().map(|w| w.start_sec).unwrap_or(0.0);
    let total_end = words.last().map(|w| w.end_sec).unwrap_or(0.0);
    let total = (total_end - total_start).max(0.0);

    let (target, min_dur, max_dur) = match clip_length_sec {
        Some(len) => {
            let target = (len as f64).clamp(10.0, 180.0);
            (target, (target * 0.75).max(8.0), target * 1.25)
        }
        None => (42.0, 35.0, 50.0),
    };

    // Short source: one clip covering everything is the honest answer.
    if total <= max_dur {
        return vec![make_clip(words)];
    }

    let mut candidates: Vec<RankedClip> = Vec::new();
    for start_idx in candidate_starts(words) {
        if let Some(end_idx) = candidate_end(words, start_idx, target, min_dur, max_dur) {
            if end_idx > start_idx {
                candidates.push(make_clip(&words[start_idx..end_idx]));
            }
        }
    }
    if candidates.is_empty() {
        return vec![make_clip(words)];
    }

    // Best first; earlier start breaks ties so output is deterministic.
    candidates.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.start_sec.partial_cmp(&b.start_sec).unwrap_or(std::cmp::Ordering::Equal))
    });

    let mut picked: Vec<RankedClip> = Vec::new();
    for candidate in candidates {
        if picked.len() >= clip_count as usize {
            break;
        }
        let overlaps = picked
            .iter()
            .any(|p| candidate.start_sec < p.end_sec && p.start_sec < candidate.end_sec);
        if !overlaps {
            picked.push(candidate);
        }
    }
    picked
}

fn candidate_starts(words: &[Word]) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut last_start_time = f64::NEG_INFINITY;
    for (i, word) in words.iter().enumerate() {
        let sentence_start = i == 0 || ends_sentence(&words[i - 1].text);
        if sentence_start || word.start_sec - last_start_time >= 5.0 {
            starts.push(i);
            last_start_time = word.start_sec;
        }
    }
    starts
}

/// Exclusive end index for a window starting at `start_idx`, preferring a
/// sentence boundary inside [min_dur, max_dur] closest to `target`.
fn candidate_end(
    words: &[Word],
    start_idx: usize,
    target: f64,
    min_dur: f64,
    max_dur: f64,
) -> Option<usize> {
    let start = words[start_idx].start_sec;
    let mut best_sentence: Option<(f64, usize)> = None; // (distance, end_idx)
    let mut best_any: Option<(f64, usize)> = None;
    for end_idx in (start_idx + 1)..=words.len() {
        let duration = words[end_idx - 1].end_sec - start;
        if duration > max_dur * 1.25 {
            break;
        }
        if duration < min_dur * 0.7 {
            continue;
        }
        let distance = (duration - target).abs();
        if best_any.map(|(d, _)| distance < d).unwrap_or(true) {
            best_any = Some((distance, end_idx));
        }
        let sentence_end = end_idx == words.len() || ends_sentence(&words[end_idx - 1].text);
        if sentence_end && duration >= min_dur && duration <= max_dur {
            if best_sentence.map(|(d, _)| distance < d).unwrap_or(true) {
                best_sentence = Some((distance, end_idx));
            }
        }
    }
    // A tail window shorter than the minimum is not a usable clip.
    let (_, end_idx) = best_sentence.or(best_any)?;
    if words[end_idx - 1].end_sec - start < min_dur * 0.7 {
        return None;
    }
    Some(end_idx)
}

fn make_clip(words: &[Word]) -> RankedClip {
    let (score, breakdown) = score_clip(words);
    RankedClip {
        start_sec: words.first().map(|w| w.start_sec).unwrap_or(0.0),
        end_sec: words.last().map(|w| w.end_sec).unwrap_or(0.0),
        score,
        breakdown,
        title: make_title(words),
        transcript_text: words
            .iter()
            .map(|w| w.text.trim())
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(" "),
    }
}

fn make_title(words: &[Word]) -> String {
    let mut title = words
        .iter()
        .take(9)
        .map(|w| w.text.trim())
        .collect::<Vec<_>>()
        .join(" ");
    title = title
        .trim_end_matches(|c| matches!(c, '.' | ',' | ';' | ':'))
        .to_string();
    if title.chars().count() > 60 {
        title = title.chars().take(57).collect::<String>().trim_end().to_string();
        title.push_str("...");
    }
    let mut chars = title.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => "Untitled clip".to_string(),
    }
}

// ---- scoring ------------------------------------------------------------

const HOOK_WORDS: &[&str] = &[
    // English
    "why", "how", "what", "stop", "never", "secret", "secrets", "mistake",
    "mistakes", "nobody", "truth", "warning", "watch", "listen", "imagine",
    "suddenly", "actually", "first", "best", "worst", "free", "money",
    "rich", "fail", "success", "shocking", "amazing", "crazy", "important",
    // Bangla (romanised, as users often write/speak it)
    "keno", "kivabe", "rohosso", "sotto", "vul", "taka", "sofol",
    "shikhun", "dekhun", "janun", "obak", "kokhono", "sobai", "sabdhane",
    // Bangla script
    "কেন", "কী", "কিভাবে", "রহস্য", "সত্য", "ভুল", "টাকা", "সফল",
    "শিখুন", "দেখুন", "জানুন", "অবাক", "কখনো", "সবাই", "সাবধানে", "ফ্রি",
];

const SHARE_WORDS: &[&str] = &[
    "secret", "secrets", "tips", "tip", "learn", "mistake", "mistakes",
    "money", "success", "truth", "warning", "free", "best", "important",
    "remember", "always", "never", "everyone", "rohosso", "shikhun",
    "taka", "sofol", "sotto", "vul", "sobai", "রহস্য", "শিখুন", "টাকা",
    "সফল", "সত্য", "ভুল", "সবাই", "মনে", "গুরুত্বপূর্ণ",
];

const QUESTION_WORDS: &[&str] = &[
    "why", "how", "what", "when", "where", "who", "keno", "kivabe", "ki",
    "kokhon", "kothay", "ke", "কেন", "কী", "কিভাবে", "কখন", "কোথায়", "কে",
];

const LIST_WORDS: &[&str] = &[
    "first", "second", "third", "finally", "prothom", "ditiyo", "tritiyo",
    "প্রথম", "দ্বিতীয়", "তৃতীয়", "শেষে",
];

/// Score one window. Public within the crate for tests and reuse.
pub(crate) fn score_clip(words: &[Word]) -> (u32, Breakdown) {
    if words.is_empty() {
        return (0, Breakdown::default());
    }
    let breakdown = Breakdown {
        hook: hook_score(words),
        retention: retention_score(words),
        clarity: clarity_score(words),
        shareability: shareability_score(words),
    };
    let total = (breakdown.hook as f64 * 0.35
        + breakdown.retention as f64 * 0.25
        + breakdown.clarity as f64 * 0.20
        + breakdown.shareability as f64 * 0.20)
        .round()
        .clamp(0.0, 100.0) as u32;
    (total, breakdown)
}

fn hook_score(words: &[Word]) -> u32 {
    let start = words[0].start_sec;
    // First ~3 seconds, but at least the first 6 words when timestamps
    // are sparse, and never more than the first 14 words.
    let mut head: Vec<&Word> = words
        .iter()
        .take_while(|w| w.start_sec - start <= 3.0)
        .collect();
    if head.len() < 6 {
        head = words.iter().take(6).collect();
    }
    let head_text = join_lower(&head);
    let first_sentence_len = words
        .iter()
        .position(|w| ends_sentence(&w.text))
        .map(|i| i + 1)
        .unwrap_or(words.len());

    let mut score = 25.0_f64;
    if words.iter().take(12).any(|w| w.text.contains('?')) {
        score += 25.0;
    }
    if head.iter().take(6).any(|w| is_word(w, QUESTION_WORDS)) {
        score += 15.0;
    }
    if words.iter().take(10).any(|w| w.text.chars().any(|c| c.is_ascii_digit())) {
        score += 15.0;
    }
    let hook_hits = head.iter().filter(|w| is_word(w, HOOK_WORDS)).count();
    score += (hook_hits as f64 * 10.0).min(30.0);
    if head_text.contains('!') {
        score += 10.0;
    }
    if first_sentence_len <= 8 {
        score += 5.0; // short, punchy opener
    }
    clamp_score(score)
}

fn retention_score(words: &[Word]) -> u32 {
    let duration = duration_of(words);
    if duration <= 0.0 {
        return 0;
    }
    let wps = words.len() as f64 / duration;
    // Speaking-pace proxy for energy: 2.0-3.4 words/sec holds attention
    // best in Shorts; much slower feels flat, much faster is hard to follow.
    let mut score = if (2.0..=3.4).contains(&wps) {
        70.0
    } else if (1.5..2.0).contains(&wps) || (3.4..=4.2).contains(&wps) {
        55.0
    } else {
        35.0
    };
    let emphatic = words
        .iter()
        .filter(|w| w.text.contains('!') || w.text.contains('?'))
        .count();
    score += ((emphatic as f64 / duration * 10.0) * 5.0).min(15.0);
    let sentences = words.iter().filter(|w| ends_sentence(&w.text)).count();
    if sentences >= 3 {
        score += 10.0;
    }
    let long_gaps = gaps(words).iter().filter(|g| **g > 2.5).count();
    score -= (long_gaps as f64 * 8.0).min(24.0);
    clamp_score(score)
}

fn clarity_score(words: &[Word]) -> u32 {
    let duration = duration_of(words);
    if duration <= 0.0 {
        return 0;
    }
    let gap_total: f64 = gaps(words).iter().sum();
    let gap_ratio = (gap_total / duration).clamp(0.0, 1.0);
    let mut score = 88.0 - gap_ratio * 130.0;
    let wps = words.len() as f64 / duration;
    if wps > 4.2 {
        score -= 15.0;
    } else if wps < 1.2 {
        score -= 10.0;
    }
    // Punctuation suggests clean sentence structure in the transcript.
    let punctuated = words.iter().filter(|w| ends_sentence(&w.text)).count();
    if punctuated >= 2 {
        score += 6.0;
    }
    clamp_score(score)
}

fn shareability_score(words: &[Word]) -> u32 {
    let mut score = 35.0_f64;
    let hits = words.iter().filter(|w| is_word(w, SHARE_WORDS)).count();
    score += (hits as f64 * 8.0).min(32.0);
    if words.last().map(|w| ends_sentence(&w.text)).unwrap_or(false) {
        score += 15.0; // complete thought, not cut mid-sentence
    }
    if words.iter().any(|w| w.text.chars().any(|c| c.is_ascii_digit())) {
        score += 10.0;
    }
    if words.iter().any(|w| is_word(w, LIST_WORDS)) {
        score += 8.0;
    }
    if words.iter().any(|w| w.text.contains('?')) {
        score += 8.0;
    }
    clamp_score(score)
}

// ---- helpers ------------------------------------------------------------

fn duration_of(words: &[Word]) -> f64 {
    match (words.first(), words.last()) {
        (Some(first), Some(last)) => (last.end_sec - first.start_sec).max(0.0),
        _ => 0.0,
    }
}

fn gaps(words: &[Word]) -> Vec<f64> {
    words
        .windows(2)
        .map(|pair| (pair[1].start_sec - pair[0].end_sec).max(0.0))
        .collect()
}

pub(crate) fn ends_sentence(text: &str) -> bool {
    let trimmed = text.trim_end_matches(|c| matches!(c, '"' | '\'' | ')' | ']' | '”' | '’'));
    trimmed.ends_with(['.', '!', '?', '।', '…'])
}

fn clean_word(text: &str) -> String {
    text.trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

fn is_word(word: &Word, list: &[&str]) -> bool {
    let cleaned = clean_word(&word.text);
    !cleaned.is_empty() && list.contains(&cleaned.as_str())
}

fn join_lower(words: &[&Word]) -> String {
    words
        .iter()
        .map(|w| w.text.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ")
}

fn clamp_score(score: f64) -> u32 {
    score.round().clamp(0.0, 100.0) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Words at 0.4s each; every 10th word ends a sentence.
    fn transcript(word_count: usize, sentence: &str) -> Vec<Word> {
        let vocab: Vec<&str> = sentence.split_whitespace().collect();
        (0..word_count)
            .map(|i| {
                let mut text = vocab[i % vocab.len()].to_string();
                if (i + 1) % 10 == 0 {
                    text.push('.');
                }
                Word {
                    text,
                    start_sec: i as f64 * 0.4,
                    end_sec: i as f64 * 0.4 + 0.35,
                }
            })
            .collect()
    }

    fn words_from(text: &str) -> Vec<Word> {
        text.split_whitespace()
            .enumerate()
            .map(|(i, w)| Word {
                text: w.to_string(),
                start_sec: i as f64 * 0.4,
                end_sec: i as f64 * 0.4 + 0.35,
            })
            .collect()
    }

    #[test]
    fn empty_transcript_gives_no_clips() {
        assert!(rank_clips(&[], 5, None).is_empty());
        assert!(rank_clips(&transcript(100, "hello world this is a test"), 0, None).is_empty());
    }

    #[test]
    fn question_hook_scores_higher_than_plain_opening() {
        let plain = words_from(
            "today we are going to talk about some things in this video and then more things after that",
        );
        let hook = words_from(
            "why do 90% of people fail at this secret mistake? watch this truth now and learn fast today",
        );
        let (_, plain_breakdown) = score_clip(&plain);
        let (_, hook_breakdown) = score_clip(&hook);
        assert!(
            hook_breakdown.hook > plain_breakdown.hook,
            "hook {} should beat plain {}",
            hook_breakdown.hook,
            plain_breakdown.hook
        );
    }

    #[test]
    fn bangla_hook_words_are_recognised() {
        let plain = words_from("আজ আমরা এই বিষয়ে কিছু কথা বলব এবং তারপর আরও কিছু কথা বলব এখানে");
        let hook = words_from("কেন সবাই এই ভুল করে? এই রহস্য জানুন এখনই দেখুন সত্য কথা আজ");
        assert!(score_clip(&hook).1.hook > score_clip(&plain).1.hook);
    }

    #[test]
    fn count_is_respected_and_clips_do_not_overlap() {
        // 600 words * 0.4s = 240s of speech.
        let words = transcript(600, "this is a simple sentence about learning new things daily");
        let clips = rank_clips(&words, 3, Some(30));
        assert_eq!(clips.len(), 3);
        for a in &clips {
            for b in &clips {
                if a.start_sec != b.start_sec {
                    assert!(
                        a.end_sec <= b.start_sec || b.end_sec <= a.start_sec,
                        "clips overlap: {:?} vs {:?}",
                        (a.start_sec, a.end_sec),
                        (b.start_sec, b.end_sec)
                    );
                }
            }
            assert!(a.end_sec - a.start_sec >= 15.0);
            assert!(a.score <= 100);
        }
    }

    #[test]
    fn auto_length_windows_are_roughly_35_to_50_seconds() {
        let words = transcript(900, "learning something new every single day keeps your mind sharp always");
        let clips = rank_clips(&words, 4, None);
        assert!(!clips.is_empty());
        for clip in &clips {
            let duration = clip.end_sec - clip.start_sec;
            assert!(
                (30.0..=55.0).contains(&duration),
                "auto clip duration {duration} out of range"
            );
        }
    }

    #[test]
    fn short_transcript_becomes_one_clip() {
        let words = transcript(50, "a short video about one simple idea today here now");
        let clips = rank_clips(&words, 5, None);
        assert_eq!(clips.len(), 1);
        assert_eq!(clips[0].start_sec, words[0].start_sec);
    }

    #[test]
    fn ranking_is_deterministic() {
        let words = transcript(600, "why do people make this mistake when learning something new daily");
        let first = rank_clips(&words, 3, None);
        let second = rank_clips(&words, 3, None);
        assert_eq!(first, second);
    }
}
