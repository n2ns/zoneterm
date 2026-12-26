use super::Settings;
use gpui::{App, Font, FontFallbacks, FontFeatures, Pixels, SharedString, font, px};
use std::sync::LazyLock;

#[cfg(windows)]
const UI_FACE: &str = "Segoe UI";
#[cfg(windows)]
const TERMINAL_FACE: &str = "Consolas";
#[cfg(windows)]
const MONO_FACE: &str = "Cascadia Mono";
// Chinese text in faces without CJK glyphs.
#[cfg(windows)]
const CJK_FACE: &str = "Microsoft YaHei UI";
// GPUI's name for the platform UI font, San Francisco on macOS.
#[cfg(target_os = "macos")]
const UI_FACE: &str = ".SystemUIFont";
#[cfg(target_os = "macos")]
const TERMINAL_FACE: &str = "SF Mono Terminal";
#[cfg(target_os = "macos")]
const MONO_FACE: &str = "Menlo";
#[cfg(target_os = "macos")]
const CJK_FACE: &str = "PingFang SC";
// The fonts of GNOME, KDE and Ubuntu. No single one is on every Linux system.
#[cfg(target_os = "linux")]
const UI_FACES: [&str; 6] = [
    "Adwaita Sans",
    "Ubuntu Sans",
    "Ubuntu",
    "Cantarell",
    "Noto Sans",
    "DejaVu Sans",
];
#[cfg(target_os = "linux")]
const MONO_FACES: [&str; 4] = [
    "Adwaita Mono",
    "Noto Sans Mono",
    "DejaVu Sans Mono",
    "Liberation Mono",
];
#[cfg(target_os = "linux")]
const UI_FACE: &str = UI_FACES[0];
#[cfg(target_os = "linux")]
const TERMINAL_FACE: &str = MONO_FACE;
#[cfg(target_os = "linux")]
const MONO_FACE: &str = MONO_FACES[0];
#[cfg(target_os = "linux")]
const CJK_FACE: &str = "Noto Sans CJK SC";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FontTarget {
    Interface,
    Sidebar,
    Tab,
    Terminal,
    Preview,
    Markdown,
}

impl FontTarget {
    pub const ALL: [Self; 6] = [
        Self::Interface,
        Self::Sidebar,
        Self::Tab,
        Self::Terminal,
        Self::Preview,
        Self::Markdown,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Interface => tr!("界面字体", "Interface font"),
            Self::Sidebar => tr!("侧栏字体", "Sidebar font"),
            Self::Tab => tr!("标签页字体", "Tab font"),
            Self::Terminal => tr!("终端字体", "Terminal font"),
            Self::Preview => tr!("文件预览", "File preview"),
            Self::Markdown => tr!("Markdown 正文", "Markdown body"),
        }
    }

    pub fn limits(self) -> (u32, u32) {
        match self {
            Self::Interface => (10, 20),
            Self::Sidebar | Self::Tab => (10, 24),
            Self::Terminal | Self::Preview | Self::Markdown => (9, 40),
        }
    }

    pub(crate) const fn defaults(self) -> (&'static str, u32) {
        match self {
            Self::Interface | Self::Sidebar | Self::Markdown => (UI_FACE, 16),
            Self::Tab => (UI_FACE, 15),
            Self::Terminal => (TERMINAL_FACE, 18),
            Self::Preview => (MONO_FACE, 16),
        }
    }

    pub(crate) fn family(self, s: &Settings) -> &SharedString {
        match self {
            Self::Interface => &s.ui_font,
            Self::Sidebar => &s.sidebar_font,
            Self::Tab => &s.tab_font,
            Self::Terminal => &s.terminal_font,
            Self::Preview => &s.preview_font,
            Self::Markdown => &s.markdown_font,
        }
    }

    pub fn face(self, s: &Settings) -> &str {
        self.family(s)
    }

    pub fn size(self, s: &Settings) -> u32 {
        match self {
            Self::Interface => s.ui_size,
            Self::Sidebar => s.sidebar_size,
            Self::Tab => s.tab_size,
            Self::Terminal => s.terminal_size,
            Self::Preview => s.preview_size,
            Self::Markdown => s.markdown_size,
        }
    }

    pub(crate) fn apply(self, s: &mut Settings, family: SharedString, size: u32) {
        let (min, max) = self.limits();
        let value = (family, size.clamp(min, max));
        match self {
            Self::Interface => (s.ui_font, s.ui_size) = value,
            Self::Sidebar => (s.sidebar_font, s.sidebar_size) = value,
            Self::Tab => (s.tab_font, s.tab_size) = value,
            Self::Terminal => (s.terminal_font, s.terminal_size) = value,
            Self::Preview => (s.preview_font, s.preview_size) = value,
            Self::Markdown => (s.markdown_font, s.markdown_size) = value,
        }
    }

    pub fn font(self, s: &Settings) -> Font {
        static FALLBACKS: LazyLock<FontFallbacks> = LazyLock::new(|| {
            FontFallbacks::from_fonts(vec!["Noto Sans SC".into(), CJK_FACE.into()])
        });
        static TERMINAL_FALLBACKS: LazyLock<FontFallbacks> =
            LazyLock::new(|| FontFallbacks::from_fonts(vec![CJK_FACE.into()]));
        let mut face = font(self.family(s).clone());
        if self == Self::Terminal {
            face.features = FontFeatures::disable_ligatures();
            face.fallbacks = Some(TERMINAL_FALLBACKS.clone());
        } else {
            face.fallbacks = Some(FALLBACKS.clone());
        }
        face
    }

    pub fn preview_size(self, s: &Settings) -> Pixels {
        let size = self.size(s) as f32;
        // Keep the preview and terminal grid on the same Cascadia Mono scale.
        if cfg!(windows) && self == Self::Terminal && self.face(s).eq_ignore_ascii_case(MONO_FACE) {
            px(size * 0.96)
        } else {
            px(size)
        }
    }

    pub(crate) fn default_face(self, cx: &App) -> SharedString {
        #[cfg(windows)]
        if self == Self::Preview && !available(MONO_FACE, cx) {
            return TERMINAL_FACE.into();
        }
        #[cfg(target_os = "macos")]
        if self == Self::Terminal && !available(TERMINAL_FACE, cx) {
            return if available("SF Mono", cx) {
                "SF Mono".into()
            } else {
                MONO_FACE.into()
            };
        }
        #[cfg(target_os = "linux")]
        {
            let faces: &[&str] = match self {
                Self::Terminal | Self::Preview => &MONO_FACES,
                _ => &UI_FACES,
            };
            if let Some(face) = faces.iter().find(|face| available(face, cx)) {
                return (*face).into();
            }
        }
        self.defaults().0.into()
    }
}

fn available(name: &str, cx: &App) -> bool {
    let text = cx.text_system();
    let face = font(name.to_owned());
    text.get_font_for_id(text.resolve_font(&face))
        .is_some_and(|resolved| resolved.family == face.family)
}

impl Settings {
    pub(super) fn default_preview_font() -> SharedString {
        FontTarget::Preview.defaults().0.into()
    }

    pub(super) const fn default_preview_size() -> u32 {
        FontTarget::Preview.defaults().1
    }

    pub(super) fn default_markdown_font() -> SharedString {
        FontTarget::Markdown.defaults().0.into()
    }

    pub(super) const fn default_markdown_size() -> u32 {
        FontTarget::Markdown.defaults().1
    }

    // Percent of the original grid height, including the font's intrinsic leading.
    pub(crate) const LINE_HEIGHT_LIMITS: (u32, u32) = (100, 140);

    pub(crate) const fn default_line_height() -> u32 {
        105
    }

    // Density is a shortcut for the existing controls, never a separate saved preference.
    pub(crate) const STANDARD_DENSITY: (u32, u32) = (
        FontTarget::Terminal.defaults().1,
        Self::default_line_height(),
    );
    pub(crate) const COMPACT_DENSITY: (u32, u32) = (16, 100);

    pub(crate) fn terminal_density(&self) -> (u32, u32) {
        (self.terminal_size, self.terminal_line_height)
    }

    pub(crate) fn set_line_height(&mut self, percent: u32) {
        let (min, max) = Self::LINE_HEIGHT_LIMITS;
        self.terminal_line_height = percent.clamp(min, max);
    }

    // Resolve only selected faces. Full font enumeration is reserved for the picker.
    pub(crate) fn resolve_fonts(&mut self, cx: &App) {
        self.set_line_height(self.terminal_line_height);
        for target in FontTarget::ALL {
            let face = if available(target.face(self), cx) {
                target.family(self).clone()
            } else {
                target.default_face(cx)
            };
            target.apply(self, face, target.size(self));
        }
    }

    pub(crate) fn ui_extent(&self, base: f32) -> Pixels {
        self.ui_px(base).max(px(base))
    }

    pub(crate) fn ui_px(&self, base: f32) -> Pixels {
        // Layout dimensions were authored at 14 px, independent of the current default.
        px(base * self.ui_size as f32 / 14.)
    }
}

#[test]
fn terminal_defaults_are_platform_specific_and_separate_from_preview() {
    let settings = Settings::default();
    #[cfg(windows)]
    assert_eq!(settings.terminal_font, "Consolas");
    #[cfg(target_os = "macos")]
    assert_eq!(settings.terminal_font, "SF Mono Terminal");
    #[cfg(target_os = "linux")]
    assert_eq!(settings.terminal_font, "Adwaita Mono");
    assert_eq!(FontTarget::Terminal.preview_size(&settings), px(18.));
    assert_eq!(settings.preview_font, MONO_FACE);
}

#[test]
fn fonts_stay_independent_and_clamp_by_target() {
    let mut prefs = Settings {
        sidebar_font: "Arial".into(),
        sidebar_size: 16,
        terminal_font: "Consolas".into(),
        terminal_size: 18,
        ..Default::default()
    };
    assert_eq!(FontTarget::Interface.face(&prefs), UI_FACE);
    assert_eq!(FontTarget::Tab.size(&prefs), 15);
    assert_eq!(prefs.sidebar_font, "Arial");
    assert_eq!(prefs.terminal_font, "Consolas");
    for target in FontTarget::ALL {
        let before = prefs.clone();
        for (value, expected) in [(0, target.limits().0), (100, target.limits().1)] {
            target.apply(&mut prefs, "Test".into(), value);
            assert_eq!(target.size(&prefs), expected);
        }
        for other in FontTarget::ALL.into_iter().filter(|&t| t != target) {
            assert_eq!(other.face(&prefs), other.face(&before));
            assert_eq!(other.size(&prefs), other.size(&before));
        }
    }
    let saved = serde_json::to_vec(&prefs).unwrap();
    assert_eq!(prefs, serde_json::from_slice(&saved).unwrap());
}

#[test]
fn missing_preview_preferences_use_independent_defaults() {
    let mut old = serde_json::to_value(Settings::default()).unwrap();
    old.as_object_mut().unwrap().remove("preview_font");
    old.as_object_mut().unwrap().remove("preview_size");
    old["terminal_font"] = "Consolas".into();
    old["terminal_size"] = 23.into();
    let prefs: Settings = serde_json::from_value(old).unwrap();
    assert_eq!(prefs.preview_font, MONO_FACE);
    assert_eq!(FontTarget::Preview.preview_size(&prefs), px(16.));
    assert_eq!(prefs.terminal_font, "Consolas");
    assert_eq!(prefs.terminal_size, 23);
}

#[test]
fn markdown_defaults_leave_custom_code_fonts_unchanged() {
    let mut old = serde_json::to_value(Settings::default()).unwrap();
    old.as_object_mut().unwrap().remove("markdown_font");
    old.as_object_mut().unwrap().remove("markdown_size");
    old["preview_font"] = "Consolas".into();
    old["preview_size"] = 19.into();
    let prefs: Settings = serde_json::from_value(old).unwrap();
    assert_eq!(prefs.markdown_font, UI_FACE);
    assert_eq!(FontTarget::Markdown.preview_size(&prefs), px(16.));
    assert_eq!(prefs.preview_font, "Consolas");
    assert_eq!(prefs.preview_size, 19);
}

#[test]
fn legacy_font_sizes_keep_their_scale_and_spacing_can_be_changed_independently() {
    let mut legacy = serde_json::to_value(Settings::default()).unwrap();
    legacy
        .as_object_mut()
        .unwrap()
        .remove("terminal_line_height");
    legacy["ui_size"] = 14.into();
    legacy["terminal_size"] = 16.into();
    let mut settings: Settings = serde_json::from_value(legacy).unwrap();
    assert_eq!(settings.ui_px(12.), px(12.));
    assert_eq!(settings.terminal_line_height, 105);
    for (value, expected) in [(0, 100), (150, 140), (120, 120)] {
        settings.set_line_height(value);
        assert_eq!(settings.terminal_line_height, expected);
        assert_eq!(settings.terminal_size, 16);
    }
    let saved = serde_json::to_vec(&settings).unwrap();
    assert_eq!(settings, serde_json::from_slice(&saved).unwrap());
}
