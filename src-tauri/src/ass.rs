//! ASS subtitle generation for burned-in captions (libass via FFmpeg's
//! `subtitles` filter).
//!
//! Canvas is the 1080x1920 export frame. Captions are centre-anchored
//! (`\an5`) at the exact `\pos(x,y)` the user dragged to in the editor,
//! grouped a few words at a time, with word-by-word karaoke highlighting:
//! in ASS karaoke the unsung text renders in SecondaryColour and sweeps
//! to PrimaryColour, so Primary = highlight colour, Secondary = normal
//! text colour. Background box = `BorderStyle=3`, outline = stroke.
//!
//! Fonts: Hind Siliguri (SIL OFL) is bundled under `fonts/` as a Tauri
//! resource; [`fonts_dir`] locates it so FFmpeg can be given
//! `fontsdir=...`. If the folder or font file is absent, libass falls
//! back to system fonts - captions still render, Bangla shaping depends
//! on whatever Bangla font the PC has.

use std::path::{Path, PathBuf};

use crate::models::{CaptionStyle, Template, Word};

pub(crate) const PLAY_RES_X: u32 = 1080;
pub(crate) const PLAY_RES_Y: u32 = 1920;

/// Default caption Y (1080x1920 space) for a template position preset.
pub(crate) fn preset_y(position_preset: &str) -> f64 {
    match position_preset {
        "top" => 360.0,
        "center" => 960.0,
        // "bottom", legacy "lower-third" and anything else
        _ => 1420.0,
    }
}

/// Locate the bundled fonts folder, if it actually contains a font file.
pub(crate) fn fonts_dir(app: &tauri::AppHandle) -> Option<PathBuf> {
    use tauri::Manager;
    let resource_dir = app.path().resource_dir().ok()?;
    for candidate in [resource_dir.join("fonts"), resource_dir.clone()] {
        if let Ok(entries) = std::fs::read_dir(&candidate) {
            let has_font = entries.flatten().any(|entry| {
                entry
                    .path()
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .map(|ext| matches!(ext.to_ascii_lowercase().as_str(), "ttf" | "otf"))
                    .unwrap_or(false)
            });
            if has_font {
                return Some(candidate);
            }
        }
    }
    None
}

/// Escape a filesystem path for use inside an FFmpeg filter argument
/// (`subtitles=filename='...':fontsdir='...'`). Windows drive colons and
/// backslashes are the usual failure points.
pub(crate) fn escape_filter_path(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .replace(':', "\\:")
        .replace('\'', "\\'")
}

/// Re-time user-edited caption text across the clip span, proportionally
/// by character count. Used when the edited text differs from the raw
/// transcript, so original per-word timings no longer line up. This is an
/// approximation and is labelled as such in the UI copy.
pub(crate) fn retime_edited_text(text: &str, start_sec: f64, end_sec: f64) -> Vec<Word> {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    if tokens.is_empty() || end_sec <= start_sec {
        return Vec::new();
    }
    let total_chars: usize = tokens.iter().map(|t| t.chars().count() + 1).sum();
    let span = end_sec - start_sec;
    let mut cursor = start_sec;
    tokens
        .iter()
        .map(|token| {
            let share = (token.chars().count() + 1) as f64 / total_chars.max(1) as f64;
            let word_start = cursor;
            let word_end = (cursor + span * share).min(end_sec);
            cursor = word_end;
            Word {
                text: token.to_string(),
                start_sec: word_start,
                end_sec: word_end.max(word_start + 0.05),
            }
        })
        .collect()
}

/// Build a complete ASS document for one clip.
///
/// `words` are the clip's words in source-timeline seconds; events are
/// emitted relative to `clip_start_sec`. The caption style wins over the
/// template for font/size/stroke/highlight/background (applying a
/// template in the editor copies its values into the caption), while the
/// template supplies primary/stroke/background colours and uppercase.
pub(crate) fn generate_ass(
    words: &[Word],
    clip_start_sec: f64,
    caption: &CaptionStyle,
    template: &Template,
) -> String {
    let style = &template.style;
    let font = if caption.font.trim().is_empty() {
        style.font.as_str()
    } else {
        caption.font.as_str()
    };
    let size_px = if caption.size_px > 0 {
        caption.size_px
    } else {
        style.size_px
    };
    let font_size = ((size_px as f64) * caption.scale.max(0.1)).round() as u32;
    let stroke_px = if caption.stroke_px > 0 || !caption.background {
        caption.stroke_px
    } else {
        style.stroke_px
    };
    let highlight = if caption.highlight_color.trim().is_empty() {
        style.highlight_color.as_str()
    } else {
        caption.highlight_color.as_str()
    };
    let border_style = if caption.background { 3 } else { 1 };
    // With BorderStyle=3 the Outline value is the box padding.
    let outline = if caption.background {
        stroke_px.max(10)
    } else {
        stroke_px
    };
    let width = caption.width.clamp(200.0, PLAY_RES_X as f64);
    let margin = (((PLAY_RES_X as f64 - width) / 2.0).round() as i64).max(0);

    let mut out = String::new();
    out.push_str("[Script Info]\n");
    out.push_str("Title: AvroClip Studio captions\n");
    out.push_str("ScriptType: v4.00+\n");
    out.push_str(&format!("PlayResX: {PLAY_RES_X}\n"));
    out.push_str(&format!("PlayResY: {PLAY_RES_Y}\n"));
    out.push_str("WrapStyle: 0\n");
    out.push_str("ScaledBorderAndShadow: yes\n\n");

    out.push_str("[V4+ Styles]\n");
    out.push_str(
        "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, \
         OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, \
         ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, \
         Alignment, MarginL, MarginR, MarginV, Encoding\n",
    );
    out.push_str(&format!(
        "Style: Default,{font},{font_size},{primary},{secondary},{outline_colour},{back},\
         -1,0,0,0,100,100,0,0,{border_style},{outline},0,5,{margin},{margin},0,1\n\n",
        // Karaoke sweep: Secondary (unsung) -> Primary (highlight).
        primary = hex_to_ass(highlight, 0x00),
        secondary = hex_to_ass(&style.primary_color, 0x00),
        outline_colour = hex_to_ass(&style.stroke_color, 0x00),
        back = hex_to_ass(&style.background_color, 0x40),
    ));

    out.push_str("[Events]\n");
    out.push_str(
        "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
    );

    for group in group_words(words) {
        let start = (group[0].start_sec - clip_start_sec).max(0.0);
        let end = (group[group.len() - 1].end_sec - clip_start_sec + 0.12).max(start + 0.2);
        let mut text = String::new();
        text.push_str(&position_tags(caption));
        if caption.animation == "typewriter" {
            // Each word fades in at its own spoken moment, in the normal
            // text colour (no karaoke sweep).
            let colour = hex_to_ass_bgr(&style.primary_color);
            for word in &group {
                let offset_ms =
                    (((word.start_sec - group[0].start_sec) * 1000.0).round() as i64).max(0);
                let mut label = escape_text(word.text.trim());
                if style.uppercase {
                    label = label.to_uppercase();
                }
                text.push_str(&format!(
                    "{{\\c{colour}\\1a&HFF&\\t({offset_ms},{},\\1a&H00&)}}{label} ",
                    offset_ms + 60
                ));
            }
        } else {
            for word in &group {
                let duration_cs =
                    (((word.end_sec - word.start_sec) * 100.0).round() as i64).max(5);
                let mut label = escape_text(word.text.trim());
                if style.uppercase {
                    label = label.to_uppercase();
                }
                text.push_str(&format!("{{\\k{duration_cs}}}{label} "));
            }
        }
        out.push_str(&format!(
            "Dialogue: 0,{},{},Default,,0,0,0,,{}\n",
            ass_time(start),
            ass_time(end),
            text.trim_end()
        ));
    }
    out
}

fn position_tags(caption: &CaptionStyle) -> String {
    let x = caption.x.clamp(0.0, PLAY_RES_X as f64).round() as i64;
    let y = caption.y.clamp(0.0, PLAY_RES_Y as f64).round() as i64;
    match caption.animation.as_str() {
        "slide" => format!("{{\\an5\\move({x},{},{x},{y},0,180)}}", y + 48),
        "fade" => format!("{{\\an5\\pos({x},{y})\\fad(90,90)}}"),
        "pop" => format!(
            "{{\\an5\\pos({x},{y})\\t(0,120,\\fscx112\\fscy112)\\t(120,260,\\fscx100\\fscy100)}}"
        ),
        "bounce" => format!(
            "{{\\an5\\pos({x},{y})\\t(0,140,\\fscx118\\fscy118)\\t(140,280,\\fscx96\\fscy96)\\t(280,400,\\fscx100\\fscy100)}}"
        ),
        // "karaoke", "none" and anything unknown: position only, the \k
        // tags already animate the highlight.
        _ => format!("{{\\an5\\pos({x},{y})}}"),
    }
}

/// Group words into caption lines: max 5 words, max ~2.8s, break on
/// sentence end or a pause longer than 0.8s.
fn group_words(words: &[Word]) -> Vec<Vec<&Word>> {
    let mut groups: Vec<Vec<&Word>> = Vec::new();
    let mut current: Vec<&Word> = Vec::new();
    for word in words {
        if word.text.trim().is_empty() {
            continue;
        }
        if let Some(previous) = current.last() {
            let gap = word.start_sec - previous.end_sec;
            let span = previous.end_sec - current[0].start_sec;
            if current.len() >= 5 || span >= 2.8 || gap > 0.8 {
                groups.push(std::mem::take(&mut current));
            }
        }
        let sentence_end = crate::ranking::ends_sentence(&word.text);
        current.push(word);
        if sentence_end && current.len() >= 2 {
            groups.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        groups.push(current);
    }
    groups
}

/// "#RRGGBB" -> ASS "&HAABBGGRR". Invalid input falls back to white.
fn hex_to_ass(hex: &str, alpha: u8) -> String {
    let value = hex.trim().trim_start_matches('#');
    let parsed = u32::from_str_radix(value, 16).ok().filter(|_| value.len() == 6);
    match parsed {
        Some(rgb) => {
            let r = (rgb >> 16) & 0xFF;
            let g = (rgb >> 8) & 0xFF;
            let b = rgb & 0xFF;
            format!("&H{alpha:02X}{b:02X}{g:02X}{r:02X}")
        }
        None => format!("&H{alpha:02X}FFFFFF"),
    }
}

/// "#RRGGBB" -> ASS colour override form "&HBBGGRR&" (for `\\c`).
fn hex_to_ass_bgr(hex: &str) -> String {
    let value = hex.trim().trim_start_matches('#');
    match u32::from_str_radix(value, 16).ok().filter(|_| value.len() == 6) {
        Some(rgb) => format!(
            "&H{:02X}{:02X}{:02X}&",
            rgb & 0xFF,
            (rgb >> 8) & 0xFF,
            (rgb >> 16) & 0xFF
        ),
        None => "&HFFFFFF&".to_string(),
    }
}

fn ass_time(seconds: f64) -> String {
    let total_cs = (seconds.max(0.0) * 100.0).round() as u64;
    let cs = total_cs % 100;
    let total_sec = total_cs / 100;
    format!(
        "{}:{:02}:{:02}.{:02}",
        total_sec / 3600,
        (total_sec / 60) % 60,
        total_sec % 60,
        cs
    )
}

fn escape_text(text: &str) -> String {
    text.replace('\\', "/")
        .replace('{', "(")
        .replace('}', ")")
        .replace('\n', " ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::CaptionStyle;
    use crate::templates::find_builtin;

    fn sample_words() -> Vec<Word> {
        ["why", "do", "people", "fail", "here?", "watch", "this", "now."]
            .iter()
            .enumerate()
            .map(|(i, text)| Word {
                text: text.to_string(),
                start_sec: 10.0 + i as f64 * 0.4,
                end_sec: 10.0 + i as f64 * 0.4 + 0.35,
            })
            .collect()
    }

    #[test]
    fn ass_has_canvas_position_karaoke_and_highlight_colour() {
        let template = find_builtin("viral-pop-yellow").expect("builtin");
        let caption = CaptionStyle::default();
        let ass = generate_ass(&sample_words(), 10.0, &caption, &template);
        assert!(ass.contains("PlayResX: 1080"));
        assert!(ass.contains("PlayResY: 1920"));
        assert!(ass.contains("\\pos(540,1420)"), "{ass}");
        assert!(ass.contains("\\k"), "karaoke tags missing: {ass}");
        // Highlight #FFD60A in ASS byte order.
        assert!(ass.contains("&H000AD6FF"), "{ass}");
        // Template is uppercase: text is transformed.
        assert!(ass.contains("WHY"), "{ass}");
    }

    #[test]
    fn background_template_uses_border_style_3() {
        let template = find_builtin("viral-box-black").expect("builtin");
        let mut caption = CaptionStyle::default();
        caption.template_id = template.id.clone();
        caption.background = true;
        caption.animation = "karaoke".to_string();
        let ass = generate_ass(&sample_words(), 10.0, &caption, &template);
        assert!(ass.contains(",3,"), "BorderStyle=3 missing: {ass}");
    }

    #[test]
    fn bangla_text_passes_through_unchanged() {
        let template = find_builtin("bangla-hind-bold").expect("builtin");
        let words = vec![
            Word { text: "কেন".to_string(), start_sec: 0.0, end_sec: 0.4 },
            Word { text: "সবাই".to_string(), start_sec: 0.4, end_sec: 0.8 },
            Word { text: "ভুল".to_string(), start_sec: 0.8, end_sec: 1.2 },
            Word { text: "করে?".to_string(), start_sec: 1.2, end_sec: 1.6 },
        ];
        let ass = generate_ass(&words, 0.0, &CaptionStyle::default(), &template);
        assert!(ass.contains("কেন"), "{ass}");
        assert!(ass.contains("ভুল"), "{ass}");
    }

    #[test]
    fn hex_colour_conversion() {
        assert_eq!(hex_to_ass("#FFD60A", 0), "&H000AD6FF");
        assert_eq!(hex_to_ass("#000000", 0x40), "&H40000000");
        assert_eq!(hex_to_ass("nonsense", 0), "&H00FFFFFF");
    }

    #[test]
    fn edited_text_is_retimed_inside_the_span() {
        let words = retime_edited_text("one two three four", 5.0, 9.0);
        assert_eq!(words.len(), 4);
        assert!(words[0].start_sec >= 5.0);
        assert!(words[3].end_sec <= 9.05);
        assert!(words.windows(2).all(|p| p[1].start_sec >= p[0].start_sec));
    }

    #[test]
    fn filter_path_escaping_handles_windows_paths() {
        let escaped = escape_filter_path(Path::new(r"C:\Users\me\clip.ass"));
        assert_eq!(escaped, r"C\:/Users/me/clip.ass");
    }
}
