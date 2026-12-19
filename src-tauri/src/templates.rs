//! Caption templates: exactly 24 builtins (4 each in Viral / Podcast /
//! Bangla / News / Minimal / Animated) plus validation for user templates.
//!
//! Fonts are named, not embedded here: "Hind Siliguri" ships as a bundled
//! resource (see fonts/.gitkeep + tauri.conf.json `resources`), the rest
//! are common system fonts with libass fallback if absent. Nothing here
//! claims a font exists on the user's PC beyond Hind Siliguri.

use crate::models::{Template, TemplateStyle};

#[allow(clippy::too_many_arguments)]
fn tpl(
    id: &str,
    name: &str,
    category: &str,
    font: &str,
    size_px: u32,
    primary: &str,
    highlight: &str,
    stroke: &str,
    stroke_px: u32,
    background: bool,
    background_color: &str,
    animation: &str,
    uppercase: bool,
    position: &str,
) -> Template {
    Template {
        id: id.to_string(),
        name: name.to_string(),
        category: category.to_string(),
        builtin: true,
        style: TemplateStyle {
            font: font.to_string(),
            size_px,
            primary_color: primary.to_string(),
            highlight_color: highlight.to_string(),
            stroke_color: stroke.to_string(),
            stroke_px,
            background,
            background_color: background_color.to_string(),
            animation: animation.to_string(),
            uppercase,
            position_preset: position.to_string(),
        },
    }
}

/// The 24 builtin templates. Ids are stable - saved projects reference them.
pub(crate) fn builtin_templates() -> Vec<Template> {
    vec![
        // ---- Viral -------------------------------------------------------
        tpl("viral-pop-yellow", "Hormozi Bold", "Viral", "Hind Siliguri", 80,
            "#FFFFFF", "#FFD60A", "#000000", 7, false, "#000000", "pop", true, "center"),
        tpl("viral-neon-green", "Beast Pop", "Viral", "Arial Black", 76,
            "#FFFFFF", "#2BFF6A", "#000000", 8, false, "#000000", "pop", true, "center"),
        tpl("viral-hot-pink", "Story Bold", "Viral", "Hind Siliguri", 78,
            "#FFFFFF", "#FF2E88", "#1A0010", 7, false, "#000000", "pop", true, "bottom"),
        tpl("viral-box-black", "Gaming Pop", "Viral", "Hind Siliguri", 72,
            "#FFFFFF", "#FFD60A", "#000000", 0, true, "#000000", "karaoke", false, "center"),
        // ---- Podcast -----------------------------------------------------
        tpl("podcast-clean-white", "Podcast Clean", "Podcast", "Hind Siliguri", 64,
            "#FFFFFF", "#7DD3FC", "#000000", 5, false, "#000000", "typewriter", false, "bottom"),
        tpl("podcast-warm-cream", "Warm Cream", "Podcast", "Georgia", 62,
            "#FFF7E6", "#F59E0B", "#2A1A00", 4, false, "#000000", "none", false, "bottom"),
        tpl("podcast-studio-blue", "Studio Blue", "Podcast", "Segoe UI", 66,
            "#FFFFFF", "#38BDF8", "#0B1E33", 6, true, "#0B1E33", "pop", false, "bottom"),
        tpl("podcast-mono", "Mono Notes", "Podcast", "Consolas", 60,
            "#E5E7EB", "#FACC15", "#000000", 4, false, "#000000", "karaoke", false, "bottom"),
        // ---- Bangla ------------------------------------------------------
        tpl("bangla-hind-bold", "Bangla Clean", "Bangla", "Hind Siliguri", 78,
            "#FFFFFF", "#FFB703", "#000000", 7, false, "#000000", "pop", false, "center"),
        tpl("bangla-shada-kalo", "Shada Kalo", "Bangla", "Hind Siliguri", 74,
            "#FFFFFF", "#FF3B30", "#000000", 8, false, "#000000", "karaoke", false, "bottom"),
        tpl("bangla-sobuj", "Islamic Clean", "Bangla", "Hind Siliguri", 74,
            "#FFFFFF", "#00C853", "#00240F", 6, true, "#00240F", "typewriter", false, "bottom"),
        tpl("bangla-lal-sobuj", "Lal Sobuj", "Bangla", "Hind Siliguri", 80,
            "#FFFFFF", "#FF1744", "#004D2B", 7, false, "#000000", "pop", false, "center"),
        // ---- News --------------------------------------------------------
        tpl("news-ticker-red", "News Box", "News", "Segoe UI", 64,
            "#FFFFFF", "#FFD60A", "#7F1D1D", 0, true, "#B91C1C", "pop", false, "bottom"),
        tpl("news-breaking", "Breaking", "News", "Arial", 70,
            "#FFFFFF", "#FF1744", "#000000", 6, false, "#000000", "pop", true, "bottom"),
        tpl("news-studio-dark", "Studio Dark", "News", "Segoe UI", 62,
            "#F8FAFC", "#60A5FA", "#0F172A", 0, true, "#0F172A", "none", false, "bottom"),
        tpl("news-headline", "Headline", "News", "Georgia", 68,
            "#111827", "#B91C1C", "#FFFFFF", 3, true, "#FFFFFF", "none", false, "bottom"),
        // ---- Minimal -----------------------------------------------------
        tpl("minimal-plain", "Minimal", "Minimal", "Segoe UI", 58,
            "#FFFFFF", "#FFFFFF", "#000000", 4, false, "#000000", "none", false, "bottom"),
        tpl("minimal-small-caps", "Small Caps", "Minimal", "Segoe UI", 54,
            "#E5E7EB", "#FACC15", "#000000", 3, false, "#000000", "none", true, "bottom"),
        tpl("minimal-soft-box", "Soft Box", "Minimal", "Hind Siliguri", 60,
            "#FFFFFF", "#A7F3D0", "#000000", 0, true, "#111827", "typewriter", false, "bottom"),
        tpl("minimal-top-line", "Quote", "Minimal", "Segoe UI", 56,
            "#FFFFFF", "#93C5FD", "#000000", 4, false, "#000000", "pop", false, "top"),
        // ---- Animated ----------------------------------------------------
        tpl("animated-pop-orange", "Pop Orange", "Animated", "Hind Siliguri", 82,
            "#FFFFFF", "#FF7A00", "#000000", 7, false, "#000000", "pop", true, "center"),
        tpl("animated-karaoke-cyan", "Karaoke", "Animated", "Hind Siliguri", 76,
            "#FFFFFF", "#00E5FF", "#00333A", 6, false, "#000000", "karaoke", false, "center"),
        tpl("animated-type-violet", "Typewriter", "Animated", "Segoe UI", 74,
            "#FFFFFF", "#C084FC", "#2E1065", 6, true, "#2E1065", "typewriter", true, "bottom"),
        tpl("animated-pop-lime", "Bounce Words", "Animated", "Arial Black", 78,
            "#111827", "#A3E635", "#FFFFFF", 5, false, "#000000", "pop", true, "center"),
    ]
}

pub(crate) fn find_builtin(id: &str) -> Option<Template> {
    builtin_templates().into_iter().find(|t| t.id == id)
}

const ANIMATIONS: &[&str] = &["pop", "karaoke", "typewriter", "none", "fade", "slide", "bounce"];
const POSITIONS: &[&str] = &["bottom", "bottom", "center", "top"];

fn is_hex_color(value: &str) -> bool {
    let v = value.trim();
    v.len() == 7
        && v.starts_with('#')
        && v[1..].chars().all(|c| c.is_ascii_hexdigit())
}

/// Validate a user-supplied template (save / import). Returns a cleaned
/// copy with `builtin` forced to false - users cannot forge a builtin.
pub(crate) fn validate_custom_template(template: &Template) -> Result<Template, String> {
    let mut clean = template.clone();
    clean.builtin = false;
    clean.id = clean.id.trim().to_string();
    clean.name = clean.name.trim().to_string();
    clean.category = clean.category.trim().to_string();
    if clean.id.is_empty()
        || !clean
            .id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("Template id must use letters, numbers, '-' or '_'.".to_string());
    }
    if clean.name.is_empty() || clean.name.chars().count() > 60 {
        return Err("Template name must be 1-60 characters.".to_string());
    }
    if clean.category.is_empty() || clean.category.chars().count() > 30 {
        return Err("Template category must be 1-30 characters.".to_string());
    }
    if find_builtin(&clean.id).is_some() {
        return Err(format!(
            "'{}' is a builtin template id; pick a different id.",
            clean.id
        ));
    }
    let style = &clean.style;
    if style.font.trim().is_empty() || style.font.chars().count() > 60 {
        return Err("Template font must be 1-60 characters.".to_string());
    }
    if !(24..=140).contains(&style.size_px) {
        return Err("Template size must be between 24 and 140 px.".to_string());
    }
    if style.stroke_px > 20 {
        return Err("Template stroke must be between 0 and 20 px.".to_string());
    }
    for (label, color) in [
        ("primary", &style.primary_color),
        ("highlight", &style.highlight_color),
        ("stroke", &style.stroke_color),
        ("background", &style.background_color),
    ] {
        if !is_hex_color(color) {
            return Err(format!("Template {label} color must look like #RRGGBB."));
        }
    }
    if !ANIMATIONS.contains(&style.animation.as_str()) {
        return Err(format!(
            "Template animation must be one of: {}.",
            ANIMATIONS.join(", ")
        ));
    }
    if !POSITIONS.contains(&style.position_preset.as_str()) {
        return Err(format!(
            "Template position must be one of: {}.",
            POSITIONS.join(", ")
        ));
    }
    Ok(clean)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn exactly_24_builtins_with_unique_ids() {
        let templates = builtin_templates();
        assert_eq!(templates.len(), 24);
        let ids: HashSet<&str> = templates.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids.len(), 24);
        assert!(templates.iter().all(|t| t.builtin));
    }

    #[test]
    fn all_six_categories_present_with_four_each() {
        let templates = builtin_templates();
        for category in ["Viral", "Podcast", "Bangla", "News", "Minimal", "Animated"] {
            let count = templates.iter().filter(|t| t.category == category).count();
            assert_eq!(count, 4, "category {category}");
        }
    }

    #[test]
    fn builtin_styles_are_valid() {
        for template in builtin_templates() {
            assert!(is_hex_color(&template.style.primary_color), "{}", template.id);
            assert!(is_hex_color(&template.style.highlight_color), "{}", template.id);
            assert!(ANIMATIONS.contains(&template.style.animation.as_str()));
            assert!(POSITIONS.contains(&template.style.position_preset.as_str()));
        }
    }

    #[test]
    fn custom_validation_forces_not_builtin_and_rejects_bad_color() {
        let mut template = builtin_templates()[0].clone();
        template.id = "my-style".to_string();
        template.builtin = true;
        let clean = validate_custom_template(&template).expect("valid template");
        assert!(!clean.builtin);

        template.style.primary_color = "red".to_string();
        assert!(validate_custom_template(&template).is_err());

        template.style.primary_color = "#FFFFFF".to_string();
        template.id = "viral-pop-yellow".to_string();
        assert!(validate_custom_template(&template).is_err());
    }
}
