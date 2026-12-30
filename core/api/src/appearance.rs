//! How the app looks: the user's light or dark choice.

use crate::Core;

/// The app's colors. Private tabs keep their own look in every theme.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Theme {
    /// Follow the device (the default).
    #[default]
    System,
    /// Always light.
    Light,
    /// Always dark.
    Dark,
}

impl Theme {
    /// Every choice, in the order settings show them.
    pub const ALL: [Theme; 3] = [Self::System, Self::Light, Self::Dark];

    /// Stable identifier used in settings files.
    pub fn id(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// The choice with this [`id`](Self::id).
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.id() == id)
    }
}

impl Core {
    /// The theme the user chose.
    pub fn theme(&self) -> Theme {
        self.theme
    }

    /// Change the theme. Shells save the settings afterwards.
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_ids_round_trip_and_the_default_follows_the_device() {
        for t in Theme::ALL {
            assert_eq!(Theme::from_id(t.id()), Some(t));
        }
        assert_eq!(Theme::default(), Theme::System);
        assert_eq!(Theme::from_id("sepia"), None);
    }
}
