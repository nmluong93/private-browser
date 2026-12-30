#![forbid(unsafe_code)]
//! The light or dark choice.

use pb_api::Theme;

use crate::BrowserCore;

/// The app's colors; private tabs keep their own look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ThemeKind {
    /// Follow the device (default).
    System,
    /// Always light.
    Light,
    /// Always dark.
    Dark,
}

impl From<ThemeKind> for Theme {
    fn from(t: ThemeKind) -> Self {
        match t {
            ThemeKind::System => Self::System,
            ThemeKind::Light => Self::Light,
            ThemeKind::Dark => Self::Dark,
        }
    }
}

impl From<Theme> for ThemeKind {
    fn from(t: Theme) -> Self {
        match t {
            Theme::System => Self::System,
            Theme::Light => Self::Light,
            Theme::Dark => Self::Dark,
        }
    }
}

#[uniffi::export]
impl BrowserCore {
    /// The theme the user chose.
    pub fn theme(&self) -> ThemeKind {
        self.lock().theme().into()
    }

    /// Change the theme; save `export_settings` afterwards.
    pub fn set_theme(&self, theme: ThemeKind) {
        self.lock().set_theme(theme.into());
    }
}
