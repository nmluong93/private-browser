//! Which address a tab shows while the page on screen and the load in
//! progress differ.
//!
//! An address the user chose shows at once. A load the page started shows
//! only when its page replaces the old one: until then the old page is
//! still on screen, running, and must not stand under another address.

use pb_ports::TabId;

use crate::{BrowserState, Tab};

/// The address of the page the engine shows and of the load in progress.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Address {
    /// The engine has shown a page in this view.
    shown: bool,
    /// That page's URL; `None` when it must not be displayed.
    page: Option<String>,
    /// What the load in progress is for, until its page is shown.
    loading: Option<String>,
}

impl Tab {
    /// The URL of the page the engine really shows, which can differ from
    /// [`Tab::url`] while a load is in progress or after one failed.
    /// `None` before the first page; `Some(None)` for a page whose URL
    /// must not be displayed.
    pub fn page_url(&self) -> Option<Option<&str>> {
        self.address.shown.then_some(self.address.page.as_deref())
    }

    /// The URL the tab is loading, or its URL when no load is known.
    pub fn loading_url(&self) -> Option<&str> {
        self.address.loading.as_deref().or(self.url.as_deref())
    }

    /// A load is in progress behind a page that is still on screen: if it
    /// ends now, nothing new was shown.
    pub fn load_not_shown(&self) -> bool {
        self.address.shown && self.address.loading.is_some()
    }

    /// The user chose `url`: show it at once.
    pub(crate) fn show_requested(&mut self, url: String) {
        self.address.loading = Some(url.clone());
        self.url = Some(url);
    }

    /// The page chose `url`: keep showing the page's own address.
    pub(crate) fn note_page_load(&mut self, url: Option<String>) {
        self.address.loading = url;
        self.show_page_address();
    }

    /// Go back to the address of the page on screen, if there is one.
    pub(crate) fn show_page_address(&mut self) {
        if self.address.shown && self.url != self.address.page {
            self.url.clone_from(&self.address.page);
        }
    }

    /// Whether `url` is already known to be the page on screen.
    pub(crate) fn shows_page(&self, url: Option<&str>) -> bool {
        self.address.loading.is_none() && self.page_url() == Some(url)
    }

    /// The engine shows the page at `url` now.
    pub(crate) fn page_shown(&mut self, url: Option<String>) {
        self.address = Address {
            shown: true,
            page: url,
            loading: None,
        };
    }

    /// The load failed: the error page stands under the failed address.
    pub(crate) fn show_failed_address(&mut self) {
        if let Some(url) = self.address.loading.take() {
            self.url = Some(url);
        }
    }

    /// The tab reloads: the failed address, or else the page on screen.
    /// Either way that page is what the user sees until the new one shows,
    /// also when an error page covered it.
    pub(crate) fn reload_address(&mut self) {
        self.address.loading = if self.load_error.is_some() {
            self.url.clone()
        } else {
            None
        };
        self.show_page_address();
    }

    /// The engine view is gone, and its page with it.
    pub(crate) fn forget_page(&mut self) {
        self.address = Address::default();
    }
}

impl BrowserState {
    /// The caller rewrote the URL of a load a command just started (the
    /// HTTPS upgrade of a stored URL): show the URL that really loads.
    pub fn replace_load_url(&mut self, id: TabId, url: &str) {
        if let Ok(i) = self.index_of(id) {
            self.tab_mut(i).show_requested(url.to_owned());
        }
    }
}
