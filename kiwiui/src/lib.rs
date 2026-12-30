#![doc = include_str!("../README.md")]

mod ffi;
pub mod font;
#[cfg(feature = "renderer")]
pub mod renderer;
pub mod skin;
mod widgets;
pub use skin::SkinAtlas;
pub use widgets::*;

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RgbaColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl RgbaColor {
    pub const TRANSPARENT: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };
    pub const BLACK: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    };
    pub const WHITE: Self = Self {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    };

    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub fn to_hex(&self) -> String {
        if self.a == 255 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
        }
    }
}

/// UI color theme for panels, buttons, and workspace chrome.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ThemeKind {
    #[default]
    RetroPlum,
    Midnight,
    Slate,
    Parchment,
    Forest,
}

impl ThemeKind {
    pub const ALL: [ThemeKind; 5] = [
        ThemeKind::RetroPlum,
        ThemeKind::Midnight,
        ThemeKind::Slate,
        ThemeKind::Parchment,
        ThemeKind::Forest,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ThemeKind::RetroPlum => "Plum",
            ThemeKind::Midnight => "Midnight",
            ThemeKind::Slate => "Slate",
            ThemeKind::Parchment => "Light",
            ThemeKind::Forest => "Forest",
        }
    }
}

/// Persistent widget state. Keep one instance per UI across frames.
pub struct UiState {
    pub focused_input: Option<&'static str>,
    pub active_slider: Option<&'static str>,
    pub text: TextEditState,
    start_time: std::time::Instant,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            focused_input: None,
            active_slider: None,
            text: TextEditState::default(),
            start_time: std::time::Instant::now(),
        }
    }
}

impl UiState {
    /// Borrow the framebuffer and current input to draw a frame.
    pub fn frame<'a>(
        &'a mut self,
        buf: &'a mut PixelBuffer,
        skin: &'a SkinAtlas,
        input: &'a InputState,
    ) -> KiwiUI<'a> {
        KiwiUI {
            buf,
            skin,
            input,
            focused_input: &mut self.focused_input,
            active_slider: &mut self.active_slider,
            tooltip: None,
            modal_blocking: false,
            start_time: self.start_time,
            text: &mut self.text,
        }
    }
}
