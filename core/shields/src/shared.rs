use std::sync::{Arc, PoisonError, RwLock};

use crate::{Decision, Matcher, RequestInfo};

/// A handle to the current [`Matcher`] that stays valid across rule
/// updates: every clone sees the rules installed most recently.
///
/// A network thread keeps one handle and calls [`decide`](Self::decide) for
/// each request; the core swaps in new rules with
/// [`replace`](Self::replace). Deciding takes a read lock only, so
/// requests on many threads never wait on each other.
#[derive(Clone, Default)]
pub struct SharedMatcher {
    current: Arc<RwLock<Option<Arc<Matcher>>>>,
}

impl SharedMatcher {
    /// Decide one request with the current rules. Allows everything until
    /// rules are installed.
    pub fn decide(&self, request: &RequestInfo) -> Decision {
        // Recover from poisoning: the value is a whole `Arc` swap, never
        // half-written.
        let current = self.current.read().unwrap_or_else(PoisonError::into_inner);
        current
            .as_deref()
            .map_or(Decision::Allow, |m| m.decide(request))
    }

    /// Whether rules are installed.
    pub fn is_loaded(&self) -> bool {
        self.current
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// Make `matcher` the current rules for every handle. The old matcher
    /// is freed once no request is using it.
    pub fn replace(&self, matcher: Matcher) {
        let new = Some(Arc::new(matcher));
        // Build outside the lock; hold the write lock only for the swap.
        let old = std::mem::replace(
            &mut *self.current.write().unwrap_or_else(PoisonError::into_inner),
            new,
        );
        drop(old);
    }
}

impl std::fmt::Debug for SharedMatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedMatcher")
            .field("loaded", &self.is_loaded())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FilterList, ResourceType};

    fn matcher(rules: &str) -> Matcher {
        Matcher::new(vec![FilterList::new(rules).unwrap()]).unwrap()
    }

    fn ad() -> RequestInfo {
        RequestInfo::new(
            "https://ads.example/a.js",
            "https://news.example/",
            ResourceType::Script,
        )
    }

    #[test]
    fn allows_everything_until_rules_are_installed() {
        let shared = SharedMatcher::default();
        assert!(!shared.is_loaded());
        assert_eq!(shared.decide(&ad()), Decision::Allow);
    }

    #[test]
    fn a_handle_taken_before_an_update_sees_the_new_rules() {
        let shared = SharedMatcher::default();
        let network_thread_copy = shared.clone();
        shared.replace(matcher("||ads.example^"));
        assert_eq!(network_thread_copy.decide(&ad()), Decision::Block);
        shared.replace(matcher("||tracker.example^"));
        assert_eq!(network_thread_copy.decide(&ad()), Decision::Allow);
    }

    #[test]
    fn handles_work_across_threads() {
        let shared = SharedMatcher::default();
        shared.replace(matcher("||ads.example^"));
        let copy = shared.clone();
        let d = std::thread::spawn(move || copy.decide(&ad()))
            .join()
            .unwrap();
        assert_eq!(d, Decision::Block);
    }

    #[test]
    fn debug_output_shows_no_rules() {
        let shared = SharedMatcher::default();
        shared.replace(matcher("||ads.example^"));
        let shown = format!("{shared:?}");
        assert!(!shown.contains("ads"), "{shown}");
    }
}
