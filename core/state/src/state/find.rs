//! Find in page (ADR 0025): the search lives in the tab's state; the
//! engine highlights matches and reports how many it found.

use pb_ports::{FindRequest, TabId};

use super::BrowserState;
use crate::{Effect, Error, FindInPage, MAX_FIND_QUERY_CHARS};

impl BrowserState {
    pub(super) fn find_in_page(&mut self, id: TabId, query: &str) -> Result<Vec<Effect>, Error> {
        let i = self.index_of(id)?;
        if query.is_empty() {
            return self.find_step(id, FindRequest::Stop);
        }
        // A tab without a view has no page to search.
        if self.tabs[i].discarded {
            return Ok(Vec::new());
        }
        let query: String = match query.char_indices().nth(MAX_FIND_QUERY_CHARS) {
            Some((cut, _)) => query[..cut].to_owned(),
            None => query.to_owned(),
        };
        if self.tabs[i].find.as_ref().is_some_and(|f| f.query == query) {
            return Ok(Vec::new());
        }
        self.tab_mut(i).find = Some(FindInPage {
            query: query.clone(),
            current: 0,
            total: 0,
        });
        Ok(vec![Effect::Find(id, FindRequest::Start(query))])
    }

    /// Next and previous only while a search is in progress. Stop always
    /// reaches a live tab: a new load ends the search in the core, but if
    /// that load never replaced the page, its highlights are still there.
    pub(super) fn find_step(&mut self, id: TabId, step: FindRequest) -> Result<Vec<Effect>, Error> {
        let i = self.index_of(id)?;
        if self.tabs[i].discarded || (self.tabs[i].find.is_none() && step != FindRequest::Stop) {
            return Ok(Vec::new());
        }
        if step == FindRequest::Stop {
            self.tab_mut(i).find = None;
        }
        Ok(vec![Effect::Find(id, step)])
    }
}
