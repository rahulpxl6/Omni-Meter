//! Bundled Inter & JetBrains Mono OpenType fonts shared across Studio (GPUI)
//! and the DirectWrite Taskbar / Floating Pill renderer so typography is
//! identically razor-sharp on every Windows system without missing font fallbacks.

pub const INTER_REGULAR: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
pub const INTER_MEDIUM: &[u8] = include_bytes!("../assets/fonts/Inter-Medium.ttf");
pub const INTER_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");
pub const INTER_BOLD: &[u8] = include_bytes!("../assets/fonts/Inter-Bold.ttf");

pub const JB_MONO_REGULAR: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf");
pub const JB_MONO_MEDIUM: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Medium.ttf");
pub const JB_MONO_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-SemiBold.ttf");

pub const UI_FONT_FAMILY: &str = "Inter";
pub const MONO_FONT_FAMILY: &str = "JetBrains Mono";
pub const PAIRED_FONT_CHOICE: &str = "Inter + Mono";

/// Resolves a user-selected font preset into `(label_family, value_family)`.
///
/// `"Inter"` uses tabular figures in Inter everywhere; `"Inter + Mono"` pairs
/// Inter micro-labels/units with JetBrains Mono numeric readouts.
pub fn resolve_font_families(choice: &str) -> (&'static str, &'static str) {
    match choice.trim() {
        "Inter + Mono" | "Consolas" => (UI_FONT_FAMILY, MONO_FONT_FAMILY),
        "JetBrains Mono" => (MONO_FONT_FAMILY, MONO_FONT_FAMILY),
        "Segoe UI" => ("Segoe UI", "Segoe UI"),
        "Cascadia Mono" => ("Cascadia Mono", "Cascadia Mono"),
        _ => (UI_FONT_FAMILY, UI_FONT_FAMILY),
    }
}

/// Returns all embedded TTF slices for registration with GPUI's `TextSystem`
/// and DirectWrite's `IDWriteInMemoryFontFileLoader`.
pub fn bundled_fonts() -> [&'static [u8]; 7] {
    [
        INTER_REGULAR,
        INTER_MEDIUM,
        INTER_SEMIBOLD,
        INTER_BOLD,
        JB_MONO_REGULAR,
        JB_MONO_MEDIUM,
        JB_MONO_SEMIBOLD,
    ]
}
