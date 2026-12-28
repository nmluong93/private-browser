//! How long history is kept.

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// How long pages stay in history before they are removed automatically.
/// Shorter is more private. Bookmarks are never removed by this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum HistoryRetention {
    /// One day.
    OneDay,
    /// One week.
    OneWeek,
    /// 30 days.
    OneMonth,
    /// 90 days (the default, ADR 0011).
    ThreeMonths,
    /// One year.
    OneYear,
    /// Until the history limit pushes pages out.
    Forever,
}

impl HistoryRetention {
    /// Every choice, shortest first, in the order settings show them.
    pub const ALL: [HistoryRetention; 6] = [
        Self::OneDay,
        Self::OneWeek,
        Self::OneMonth,
        Self::ThreeMonths,
        Self::OneYear,
        Self::Forever,
    ];

    /// Stable identifier used in settings files.
    pub fn id(self) -> &'static str {
        match self {
            Self::OneDay => "1d",
            Self::OneWeek => "7d",
            Self::OneMonth => "30d",
            Self::ThreeMonths => "90d",
            Self::OneYear => "365d",
            Self::Forever => "forever",
        }
    }

    /// The choice with this [`id`](Self::id).
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.id() == id)
    }

    /// Longest age a page may reach, or `None` to keep pages until the
    /// history limit removes them.
    pub fn max_age_ms(self) -> Option<u64> {
        let days = match self {
            Self::OneDay => 1,
            Self::OneWeek => 7,
            Self::OneMonth => 30,
            Self::ThreeMonths => 90,
            Self::OneYear => 365,
            Self::Forever => return None,
        };
        Some(days * DAY_MS)
    }
}

/// When to close normal tabs nobody has used for a while (ADR 0024).
/// Off by default; pinned and private tabs are never closed by it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum TabRetention {
    /// Keep tabs until the user closes them (the default).
    #[default]
    Never,
    /// Close tabs unused for a day.
    OneDay,
    /// Close tabs unused for a week.
    OneWeek,
    /// Close tabs unused for 30 days.
    OneMonth,
}

impl TabRetention {
    /// Every choice, in the order settings show them.
    pub const ALL: [TabRetention; 4] = [Self::Never, Self::OneDay, Self::OneWeek, Self::OneMonth];

    /// Stable identifier used in settings files.
    pub fn id(self) -> &'static str {
        match self {
            Self::Never => "never",
            Self::OneDay => "1d",
            Self::OneWeek => "7d",
            Self::OneMonth => "30d",
        }
    }

    /// The choice with this [`id`](Self::id).
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.id() == id)
    }

    /// Whole days a tab may go unused, or `None` to keep tabs.
    pub fn max_idle_days(self) -> Option<u32> {
        match self {
            Self::Never => None,
            Self::OneDay => Some(1),
            Self::OneWeek => Some(7),
            Self::OneMonth => Some(30),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip_and_unknown_ids_are_refused() {
        for r in HistoryRetention::ALL {
            assert_eq!(HistoryRetention::from_id(r.id()), Some(r));
        }
        assert_eq!(HistoryRetention::from_id("10y"), None);
    }

    #[test]
    fn choices_are_ordered_from_shortest_to_forever() {
        let ages: Vec<_> = HistoryRetention::ALL
            .iter()
            .map(|r| r.max_age_ms().unwrap_or(u64::MAX))
            .collect();
        assert!(ages.windows(2).all(|w| w[0] < w[1]));
        assert!(HistoryRetention::ALL.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(HistoryRetention::Forever.max_age_ms(), None);
    }

    #[test]
    fn tab_retention_ids_round_trip_and_default_to_never() {
        for r in TabRetention::ALL {
            assert_eq!(TabRetention::from_id(r.id()), Some(r));
        }
        assert_eq!(TabRetention::default(), TabRetention::Never);
        assert_eq!(TabRetention::Never.max_idle_days(), None);
        assert_eq!(TabRetention::OneWeek.max_idle_days(), Some(7));
        assert_eq!(TabRetention::from_id("2d"), None);
    }
}
