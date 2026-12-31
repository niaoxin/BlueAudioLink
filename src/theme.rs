use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeId {
    AuroraDark,
    SakuraMist,
    EmeraldPine,
    SunsetAmber,
    FrostLight,
}

impl ThemeId {
    pub const ALL: [ThemeId; 5] = [
        ThemeId::AuroraDark,
        ThemeId::SakuraMist,
        ThemeId::EmeraldPine,
        ThemeId::SunsetAmber,
        ThemeId::FrostLight,
    ];

    pub fn key(self) -> &'static str {
        match self {
            ThemeId::AuroraDark => "aurora_dark",
            ThemeId::SakuraMist => "sakura_mist",
            ThemeId::EmeraldPine => "emerald_pine",
            ThemeId::SunsetAmber => "sunset_amber",
            ThemeId::FrostLight => "frost_light",
        }
    }

    pub fn from_key(k: &str) -> Self {
        match k.trim().to_ascii_lowercase().as_str() {
            "sakura_mist" => ThemeId::SakuraMist,
            "emerald_pine" => ThemeId::EmeraldPine,
            "sunset_amber" => ThemeId::SunsetAmber,
            "frost_light" => ThemeId::FrostLight,
            _ => ThemeId::AuroraDark,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            ThemeId::AuroraDark => "极光深海",
            ThemeId::SakuraMist => "樱花霓虹",
            ThemeId::EmeraldPine => "森境翡翠",
            ThemeId::SunsetAmber => "落日琥珀",
            ThemeId::FrostLight => "晴空霜白",
        }
    }

    pub fn palette(self) -> ThemePalette {
        match self {
            ThemeId::AuroraDark => ThemePalette {
                is_dark: true,
                window_tint: rgba(12, 18, 30, 0.34),
                card_bg: rgba(20, 29, 46, 0.62),
                card_bg_hover: rgba(30, 44, 68, 0.72),
                card_border: rgba(148, 197, 255, 0.16),
                item_selected_bg: rgba(56, 189, 248, 0.22),
                item_selected_border: rgba(56, 189, 248, 0.55),
                text_primary: rgba(241, 245, 249, 0.98),
                text_secondary: rgba(168, 186, 210, 0.90),
                text_on_accent: rgba(10, 18, 30, 0.98),
                accent: rgba(56, 189, 248, 1.0),
                accent_hover: rgba(100, 208, 255, 1.0),
                secondary_btn_bg: rgba(38, 52, 76, 0.68),
                secondary_btn_hover: rgba(52, 70, 102, 0.82),
                track_bg: rgba(10, 15, 26, 0.55),
                switch_off_bg: rgba(71, 85, 105, 0.62),
                switch_knob: rgba(248, 250, 252, 0.98),
                ok: rgba(16, 185, 129, 1.0),
                warn: rgba(245, 158, 11, 1.0),
                danger: rgba(248, 113, 113, 1.0),
                swatch: rgba(56, 189, 248, 1.0),
            },
            ThemeId::SakuraMist => ThemePalette {
                is_dark: true,
                window_tint: rgba(26, 14, 34, 0.36),
                card_bg: rgba(40, 22, 50, 0.62),
                card_bg_hover: rgba(58, 32, 72, 0.72),
                card_border: rgba(244, 150, 205, 0.20),
                item_selected_bg: rgba(244, 114, 182, 0.22),
                item_selected_border: rgba(244, 114, 182, 0.60),
                text_primary: rgba(253, 242, 248, 0.98),
                text_secondary: rgba(218, 180, 208, 0.90),
                text_on_accent: rgba(32, 12, 28, 0.98),
                accent: rgba(244, 114, 182, 1.0),
                accent_hover: rgba(251, 148, 202, 1.0),
                secondary_btn_bg: rgba(64, 36, 78, 0.68),
                secondary_btn_hover: rgba(84, 48, 102, 0.82),
                track_bg: rgba(22, 10, 28, 0.55),
                switch_off_bg: rgba(98, 66, 112, 0.62),
                switch_knob: rgba(255, 245, 250, 0.98),
                ok: rgba(52, 211, 153, 1.0),
                warn: rgba(251, 191, 36, 1.0),
                danger: rgba(251, 113, 133, 1.0),
                swatch: rgba(244, 114, 182, 1.0),
            },
            ThemeId::EmeraldPine => ThemePalette {
                is_dark: true,
                window_tint: rgba(10, 24, 22, 0.36),
                card_bg: rgba(16, 36, 34, 0.62),
                card_bg_hover: rgba(24, 52, 48, 0.72),
                card_border: rgba(94, 234, 212, 0.18),
                item_selected_bg: rgba(52, 211, 153, 0.20),
                item_selected_border: rgba(52, 211, 153, 0.58),
                text_primary: rgba(236, 253, 245, 0.98),
                text_secondary: rgba(167, 214, 198, 0.90),
                text_on_accent: rgba(6, 28, 22, 0.98),
                accent: rgba(52, 211, 153, 1.0),
                accent_hover: rgba(90, 228, 178, 1.0),
                secondary_btn_bg: rgba(26, 58, 52, 0.68),
                secondary_btn_hover: rgba(36, 78, 70, 0.82),
                track_bg: rgba(8, 20, 18, 0.55),
                switch_off_bg: rgba(55, 92, 84, 0.62),
                switch_knob: rgba(240, 253, 249, 0.98),
                ok: rgba(52, 211, 153, 1.0),
                warn: rgba(251, 191, 36, 1.0),
                danger: rgba(248, 113, 113, 1.0),
                swatch: rgba(52, 211, 153, 1.0),
            },
            ThemeId::SunsetAmber => ThemePalette {
                is_dark: true,
                window_tint: rgba(28, 18, 12, 0.36),
                card_bg: rgba(42, 28, 20, 0.64),
                card_bg_hover: rgba(58, 40, 28, 0.74),
                card_border: rgba(251, 191, 36, 0.20),
                item_selected_bg: rgba(251, 191, 36, 0.20),
                item_selected_border: rgba(251, 191, 36, 0.60),
                text_primary: rgba(255, 249, 238, 0.98),
                text_secondary: rgba(222, 194, 166, 0.90),
                text_on_accent: rgba(34, 18, 8, 0.98),
                accent: rgba(251, 191, 36, 1.0),
                accent_hover: rgba(253, 210, 92, 1.0),
                secondary_btn_bg: rgba(66, 46, 34, 0.68),
                secondary_btn_hover: rgba(88, 62, 46, 0.82),
                track_bg: rgba(24, 14, 10, 0.55),
                switch_off_bg: rgba(102, 78, 62, 0.62),
                switch_knob: rgba(255, 251, 242, 0.98),
                ok: rgba(52, 211, 153, 1.0),
                warn: rgba(251, 146, 60, 1.0),
                danger: rgba(248, 113, 113, 1.0),
                swatch: rgba(251, 191, 36, 1.0),
            },
            ThemeId::FrostLight => ThemePalette {
                is_dark: false,
                window_tint: rgba(242, 247, 255, 0.36),
                card_bg: rgba(255, 255, 255, 0.70),
                card_bg_hover: rgba(255, 255, 255, 0.86),
                card_border: rgba(15, 23, 42, 0.11),
                item_selected_bg: rgba(14, 165, 233, 0.14),
                item_selected_border: rgba(2, 132, 199, 0.55),
                text_primary: rgba(15, 23, 42, 0.96),
                text_secondary: rgba(71, 85, 105, 0.92),
                text_on_accent: rgba(255, 255, 255, 0.99),
                accent: rgba(2, 132, 199, 1.0),
                accent_hover: rgba(3, 105, 161, 1.0),
                secondary_btn_bg: rgba(226, 236, 248, 0.82),
                secondary_btn_hover: rgba(203, 222, 244, 0.92),
                track_bg: rgba(15, 23, 42, 0.10),
                switch_off_bg: rgba(148, 163, 184, 0.58),
                switch_knob: rgba(255, 255, 255, 0.99),
                ok: rgba(5, 150, 105, 1.0),
                warn: rgba(217, 119, 6, 1.0),
                danger: rgba(220, 38, 38, 1.0),
                swatch: rgba(240, 248, 255, 1.0),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackdropMode {
    Acrylic, // DWMSBT_TRANSIENTWINDOW (strong frosted glass blur)
    Mica,    // DWMSBT_MAINWINDOW (soft translucent wallpaper tint)
}

impl BackdropMode {
    pub fn key(self) -> &'static str {
        match self {
            BackdropMode::Acrylic => "acrylic",
            BackdropMode::Mica => "mica",
        }
    }

    pub fn from_key(k: &str) -> Self {
        match k.trim().to_ascii_lowercase().as_str() {
            "mica" => BackdropMode::Mica,
            _ => BackdropMode::Acrylic,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            BackdropMode::Acrylic => "毛玻璃",
            BackdropMode::Mica => "云母",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            BackdropMode::Acrylic => BackdropMode::Mica,
            BackdropMode::Mica => BackdropMode::Acrylic,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub is_dark: bool,
    pub window_tint: D2D1_COLOR_F,
    pub card_bg: D2D1_COLOR_F,
    pub card_bg_hover: D2D1_COLOR_F,
    pub card_border: D2D1_COLOR_F,
    pub item_selected_bg: D2D1_COLOR_F,
    pub item_selected_border: D2D1_COLOR_F,
    pub text_primary: D2D1_COLOR_F,
    pub text_secondary: D2D1_COLOR_F,
    pub text_on_accent: D2D1_COLOR_F,
    pub accent: D2D1_COLOR_F,
    pub accent_hover: D2D1_COLOR_F,
    pub secondary_btn_bg: D2D1_COLOR_F,
    pub secondary_btn_hover: D2D1_COLOR_F,
    pub track_bg: D2D1_COLOR_F,
    pub switch_off_bg: D2D1_COLOR_F,
    pub switch_knob: D2D1_COLOR_F,
    pub ok: D2D1_COLOR_F,
    pub warn: D2D1_COLOR_F,
    pub danger: D2D1_COLOR_F,
    pub swatch: D2D1_COLOR_F,
}

pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: (r as f32) / 255.0,
        g: (g as f32) / 255.0,
        b: (b as f32) / 255.0,
        a,
    }
}
