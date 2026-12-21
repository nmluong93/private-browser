use std::fmt;

use crate::Error;

/// Largest filter list accepted, in bytes. EasyList is about 1.5 MB; the
/// margin leaves room for growth while bounding parse time and memory on
/// hostile input.
pub const MAX_LIST_BYTES: usize = 8 * 1024 * 1024;

/// Most filter lists accepted at once.
pub const MAX_LISTS: usize = 16;

/// One filter list in Adblock Plus / uBlock syntax (EasyList, EasyPrivacy, ...).
///
/// List text is untrusted input: its size is bounded here, and parsing is
/// done by `adblock-rust`, which skips lines it cannot parse.
#[derive(Clone, PartialEq, Eq)]
pub struct FilterList {
    text: String,
}

impl FilterList {
    /// Wrap list text, rejecting lists over [`MAX_LIST_BYTES`].
    pub fn new(text: impl Into<String>) -> Result<Self, Error> {
        let text = text.into();
        if text.len() > MAX_LIST_BYTES {
            return Err(Error::ListTooLarge {
                bytes: text.len(),
                limit: MAX_LIST_BYTES,
            });
        }
        Ok(Self { text })
    }

    /// The list text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Take the list text without copying it.
    pub fn into_text(self) -> String {
        self.text
    }
}

// Lists are not secret, but they are large: print the size only.
impl fmt::Debug for FilterList {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FilterList")
            .field("bytes", &self.text.len())
            .finish()
    }
}

/// Reject more than [`MAX_LISTS`] lists.
pub(crate) fn check_count(lists: &[FilterList]) -> Result<(), Error> {
    if lists.len() > MAX_LISTS {
        return Err(Error::TooManyLists {
            count: lists.len(),
            limit: MAX_LISTS,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_list_at_the_size_limit() {
        let text = "!".repeat(MAX_LIST_BYTES);
        assert!(FilterList::new(text).is_ok());
    }

    #[test]
    fn rejects_list_over_the_size_limit() {
        let text = "!".repeat(MAX_LIST_BYTES + 1);
        assert_eq!(
            FilterList::new(text),
            Err(Error::ListTooLarge {
                bytes: MAX_LIST_BYTES + 1,
                limit: MAX_LIST_BYTES
            })
        );
    }

    #[test]
    fn debug_output_shows_size_not_content() {
        let list = FilterList::new("||ads.example^").unwrap();
        let shown = format!("{list:?}");
        assert!(!shown.contains("ads.example"), "{shown}");
        assert!(shown.contains("14"), "{shown}");
    }

    #[test]
    fn rejects_too_many_lists() {
        let lists = vec![FilterList::new("").unwrap(); MAX_LISTS + 1];
        assert_eq!(
            check_count(&lists),
            Err(Error::TooManyLists {
                count: MAX_LISTS + 1,
                limit: MAX_LISTS
            })
        );
        assert_eq!(check_count(&lists[..MAX_LISTS]), Ok(()));
    }
}
