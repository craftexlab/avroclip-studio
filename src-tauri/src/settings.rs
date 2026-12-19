//! Settings validation and the whisper model catalogue.
//!
//! The `get_settings` / `update_settings` commands live in engine.rs with
//! the other commands; this module only holds the pure validation logic so
//! it stays trivially testable.

use crate::models::{Options, Settings};

/// ggml models offered in the UI, smallest first. Names map 1:1 to files
/// `ggml-{name}.bin` in the whisper.cpp Hugging Face repo and to the local
/// `models/` folder in the app data directory.
pub(crate) const MODELS: &[&str] = &[
    "tiny",
    "base",
    "small",
    "medium",
    "large-v3-turbo",
    "large-v3",
];

pub(crate) fn is_valid_model(model: &str) -> bool {
    MODELS.contains(&model)
}

/// DTW preset name for whisper-cli `-dtw`, used for token-level timestamps.
/// Returns `None` for an unknown model (then `-dtw` is simply not passed).
pub(crate) fn dtw_preset(model: &str) -> Option<&'static str> {
    match model {
        "tiny" => Some("tiny"),
        "base" => Some("base"),
        "small" => Some("small"),
        "medium" => Some("medium"),
        "large-v3-turbo" => Some("large.v3.turbo"),
        "large-v3" => Some("large.v3"),
        _ => None,
    }
}

fn valid_language(language: &str) -> bool {
    matches!(language, "auto" | "bn" | "en")
}

/// Normalise a mode string from the UI to "audio-first" or "full".
/// Unknown values fall back to "audio-first" (the low-bandwidth default).
pub(crate) fn normalise_mode(mode: &str) -> String {
    match mode {
        "full" | "video" | "full-video" => "full".to_string(),
        _ => "audio-first".to_string(),
    }
}

pub(crate) fn validate_settings(settings: &Settings) -> Result<Settings, String> {
    if !is_valid_model(&settings.model) {
        return Err(format!(
            "Unknown whisper model '{}'. Choose one of: {}.",
            settings.model,
            MODELS.join(", ")
        ));
    }
    if !valid_language(&settings.language) {
        return Err("Language must be 'auto', 'bn' or 'en'.".to_string());
    }
    if settings.clip_count == 0 || settings.clip_count > 20 {
        return Err("Clip count must be between 1 and 20.".to_string());
    }
    if let Some(len) = settings.clip_length_sec {
        if !(10..=180).contains(&len) {
            return Err("Clip length must be between 10 and 180 seconds.".to_string());
        }
    }
    let mut clean = settings.clone();
    clean.mode = normalise_mode(&settings.mode);
    if let Some(dir) = &clean.output_dir {
        if dir.trim().is_empty() {
            clean.output_dir = None;
        }
    }
    Ok(clean)
}

pub(crate) fn validate_options(options: &Options) -> Result<Options, String> {
    if options.clip_count == 0 || options.clip_count > 20 {
        return Err("Clip count must be between 1 and 20.".to_string());
    }
    if !valid_language(&options.language) {
        return Err("Language must be 'auto', 'bn' or 'en'.".to_string());
    }
    if let Some(len) = options.clip_length_sec {
        if !(10..=180).contains(&len) {
            return Err("Clip length must be between 10 and 180 seconds.".to_string());
        }
    }
    let mut clean = options.clone();
    clean.mode = normalise_mode(&options.mode);
    Ok(clean)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        assert!(validate_settings(&Settings::default()).is_ok());
        assert!(validate_options(&Options::default()).is_ok());
    }

    #[test]
    fn rejects_unknown_model_and_language() {
        let mut s = Settings::default();
        s.model = "huge".to_string();
        assert!(validate_settings(&s).is_err());
        let mut o = Options::default();
        o.language = "fr".to_string();
        assert!(validate_options(&o).is_err());
    }

    #[test]
    fn mode_normalisation() {
        assert_eq!(normalise_mode("full"), "full");
        assert_eq!(normalise_mode("audio"), "audio-first");
        assert_eq!(normalise_mode("whatever"), "audio-first");
    }
}
