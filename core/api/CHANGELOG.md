# pb-api changelog

All notable changes to the public API of the core. This crate follows
[Semantic Versioning](https://semver.org/); breaking changes need a major
version bump and a migration note here.

## 0.1.0 (unreleased)

- Google as a search engine the user can choose (ADR 0035). New
  `SearchEngine::Google`, saved as `"google"`. FFI: `SearchEngineKind::Google`.
  The default stays DuckDuckGo, and a settings file that moves searches to
  Google counts as weakening privacy. **Breaking:** exhaustive matches need the new
  variant. Migration: name it in settings, with a note that Google may link
  searches to the user.
- Ads that cover the page and taps turned against the user (ADR 0034). New
  `Tap`, `Overlay`, `SharedMatcher::refuses_tab`, `refuses_leaving` and
  `is_ad_overlay`, and `PageCosmetics::overlays`. FFI: `TapInfo`,
  `OverlayInfo`, the same methods on `RequestMatcher`, and
  `PageCosmetics::overlays`. **Breaking:** code that builds `PageCosmetics`
  field by field needs `overlays`.
- Warnings about dangerous sites (ADR 0032). New `SiteGuard` with
  `load` and `refuses`, `Core::site_guard`, `Core::open_dangerous_site`,
  `Error::NoSiteWarning`, `DangerousSites` and `MAX_OPENED_SITES`. FFI: the
  same. `Command::Stop` and `Command::GoBack` close this warning when a page
  is behind it.
  **Breaking:** exhaustive matches need `LoadError::DangerousSite`,
  `ErrorAction::ReturnToPage` and `ErrorAction::OpenDangerousSite`.
  Migration: load the list before the first page, ask `refuses` before every
  main page and frame, and report `LoadFailed` with `DangerousSite`.
- Video downloads (ADR 0031). New `Core::note_media` (`MediaReport`) and
  `Core::videos` (`FoundVideo`, `VideoAccess`, `VideoRequest`), and from the
  new crate `pb-media`: `Manifest`, `Quality`, `Plan`, `Piece`, `PieceKey`,
  `ByteRange`, `Container`, `MediaKind` and `MediaError`. FFI:
  `BrowserCore::note_media` and `videos`, the objects `FoundVideo` and
  `VideoManifest`, and `max_manifest_bytes`. Additive.
- A download button on each video. New `Core::videos_of` (`Player`) and
  `Manifest::lasts`; `MediaReport` gains `frame` and `Plan` gains
  `duration_ms`. FFI: `BrowserCore::videos_of`, `VideoManifest::lasts`, and
  `note_media` takes `frame`. **Breaking** only for code that builds
  `MediaReport` or `Plan`, neither released yet.
- Light and dark theme. New `Theme`, `Core::theme` and
  `Core::set_theme`. Settings files gain an optional `"theme"` field;
  older files read it as `system`. FFI: `ThemeKind`, `BrowserCore::theme`
  and `set_theme`. **Breaking:** `Settings` gains the field `theme`.
- `Core::address_bar_rows_as_typed`: the drop-down without a completion.
  `Core::address_bar_recent`: the rows before anything is typed.
  FFI: the same methods. Additive.
- Stronger ad blocking (ADR 0030). New `ResourceType::Popup`: ask before a
  page opens a new tab. New `PageCosmetics::procedural`, hiding rules that
  need the content script; `:style()` rules are now part of `hide_css`.
  FFI: `ResourceKind::Popup` and `PageCosmetics::procedural_rules`.
  **Breaking:** exhaustive matches on `ResourceType` need the new variant,
  and code that builds `PageCosmetics` field by field needs `procedural`.
- A page never stands under an address it does not have (ADR 0029). New
  `Command::NavigateFromPage` for loads a page asks for, and
  `EngineEvent::LoadingUrl` for the address of a load that shows no page
  yet; `Tab::page_url`, `Tab::loading_url` and `Tab::load_not_shown`. FFI:
  the same `BrowserCommand` and `EngineEventInfo` variants. A load that
  ends without a page gives the tab its old address back and is not a
  visit. Permissions also need the page on screen to be on the tab's site.
  **Breaking:** exhaustive matches on `Command` and `EngineEvent` need the
  new variants. Migration: dispatch `NavigateFromPage` instead of
  `Navigate` for links and scripts (also after `clean_link`), send
  `LoadingUrl` when a page starts a load and right before `LoadFailed`,
  and send `UrlChanged` only for the page on screen.
- `display_host(url)`: what the address bar shows, with an unusual port.
  FFI: the same function. Additive.
- `registrable_domain(site)`, for engines that clear website data by
  registrable domain only (GeckoView). FFI: the same function. Additive.
- Close duplicate tabs. New `BrowserState::duplicate_tabs(private)`
  (one window mode at a time; pages compared without fragments except
  app routes `#/` and `#!`; the active and pinned tabs stay); close them with `Command::CloseTabs`. FFI:
  `BrowserCore::duplicate_tabs`. Additive.
- Request desktop site (ADR 0028). New `Command::SetDesktopMode`,
  `Effect::SetDesktopMode` and `Tab::desktop_mode`. FFI:
  `BrowserCommand::SetDesktopMode` and `TabInfo::desktop_mode`.
  **Breaking:** `EnginePort` and `EngineAdapter` gain `set_desktop_mode`,
  and exhaustive matches on `Command` and `Effect` need the new variants.
- Sound in tabs (ADR 0027). New `EngineEvent::AudioChanged`,
  `Command::SetTabMuted`, `Effect::SetMuted`, `Tab::playing_audio` and
  `Tab::muted`, `Tab::audible`, `MAX_AUDIBLE_SPARED` and the
  `EngineCapabilities::tab_audio` capability (muting is refused without
  it). Up to 4 audible tabs are spared by the live-tab budget and
  `DiscardBackgroundTabs`. FFI: the same `BrowserCommand` and
  `EngineEventInfo` variants and `TabInfo::playing_audio`/`muted`, and
  `EngineCapabilitiesInfo::tab_audio`. **Breaking:** `EnginePort` and `EngineAdapter` gain `set_muted`, and
  exhaustive matches on `Command`, `Effect` and `EngineEvent` need the
  new variants.
- Recently closed tabs. New `BrowserState::recently_closed(limit)`
  (`RecentlyClosed`, newest first, never private tabs),
  `Command::ReopenClosedTabAt(position)` and `Command::ClearClosedTabs`.
  FFI: `BrowserCore::recently_closed`, `ClosedTabInfo` and the same
  `BrowserCommand` variants. **Breaking:** exhaustive matches on
  `Command` need the new variants.
- Page zoom per site (ADR 0026). New `Core::zoom_in`, `zoom_out`,
  `reset_zoom`, `page_zoom`, `zoomed_sites` and `forget_site_zoom`;
  `SiteZoom`, `ZOOM_LEVELS`, `DEFAULT_ZOOM`, `MAX_ZOOM_SITES` and
  `PrivacyError::InvalidZoom`. Settings files gain an optional
  `"site_zoom"` field. FFI: the same `BrowserCore` methods,
  `SiteZoomInfo` and `zoom_levels()`. **Breaking:** `EnginePort` and
  `EngineAdapter` gain `set_zoom` (adapters must implement it), and code
  that builds `Settings` field by field needs `site_zoom`.
- Find in page (ADR 0025). New `Command::FindInPage`, `FindNext`,
  `FindPrevious` and `StopFinding`, `Tab::find` (`FindInPage`),
  `MAX_FIND_QUERY_CHARS`, `EngineEvent::FindResult` and `FindRequest`.
  FFI: the same `BrowserCommand` variants, `TabInfo::find` (`FindInfo`),
  `EngineEventInfo::FindResult`, `FindRequestInfo` and
  `max_find_query_chars`. **Breaking:** `EnginePort` and
  `EngineAdapter` gain `find` (adapters must implement it), and
  exhaustive matches on `Command`, `Effect` and `EngineEvent` need the new
  variants.
- Closing inactive tabs and chosen tabs (ADR 0024). New
  `Command::CloseTabs`, `Core::close_inactive_tabs`, `TabRetention` and
  `PrivacyPolicy::close_inactive_tabs` (default `Never`; settings key
  `"close_inactive_tabs"`). Sessions gain an optional per-tab `"used"`
  day. FFI: `BrowserCommand::CloseTabs`, `BrowserCore::close_inactive_tabs`,
  `TabRetentionKind` and `PolicyInfo::close_inactive_tabs`. **Breaking:**
  exhaustive matches on `Command` need the new variant, and code that
  builds `PolicyInfo` or `PrivacyPolicy` field by field needs the new
  field.
- Protection summary (ADR 0023). New `Core::set_stats_day`,
  `protection_stats`, `ProtectionStats` and `STATS_DAYS`. The counts are
  saved in the session file (new optional `"stats"` field; older
  sessions still restore). Burn resets them. FFI: the same
  `BrowserCore` methods and `ProtectionStatsInfo`. Additive.
- Address bar rows and inline completion (ADR 0022). New
  `Core::address_bar_rows`, `AddressRow`, `AddressRows` and
  `MAX_TAB_ROWS`. FFI: `BrowserCore::address_bar_rows`, `AddressRowInfo`
  and `AddressBarInfo`. Additive.
- Live-tab budget, recent tabs and tab search (ADR 0021). New
  `Core::set_live_tab_limit`, `live_tab_limit`, `recent_tabs(private, limit)` and
  `DEFAULT_LIVE_TABS` (8, on by default: older background tabs are now
  discarded when a tab becomes live); `BrowserState::find_tabs` and
  `MAX_TAB_QUERY_BYTES`. FFI: `BrowserCore::set_live_tab_limit`,
  `live_tab_limit`, `recent_tabs` and `find_tabs`. **Behaviour change:**
  older background tabs are now discarded by default; call
  `set_live_tab_limit(0)` for the old behaviour.
- Crash-safe Burn and "Forget this site" (ADR 0020). **Breaking:**
  `Core::on_launch` takes `burn_pending` (from `DataStore::burn_pending`)
  and `LaunchPlan` gains `finish_burn`; `EnginePort` gains
  `clear_site_data` (adapters must implement it). New `Core::forget_site`
  returning `ForgetPlan`; `DataStore::begin_burn`, `burn_pending`,
  `finish_burn`, `forget_site`; `StoreError::InvalidSite`;
  `BrowserState::forget_closed_tabs`; `EngineCall::ClearSiteData` in the
  fakes. FFI: `BrowserCore::forget_site`, `ForgetPlanInfo`,
  `LaunchInfo::finish_burn`, the same `BrowserData` methods, and
  `EngineAdapter::clear_site_data`.
- Tab arrangement: new commands `MoveTab`, `SetTabPinned`, `DuplicateTab`,
  `CloseOtherTabs` and `CloseTabsToRight` (also on `BrowserCommand`).
  `Tab::pinned` and `TabInfo::pinned`; `BrowserState::pinned_count`.
  Pinned tabs always come first. `ReopenClosedTab` now reopens a whole
  batch closed by one command. **Breaking:** `RestoredTab` has a new
  `pinned` field; set it to `false` where tabs are built by hand. Saved
  sessions gain an optional `"pinned": true` per tab; older sessions read
  as before.
- GeckoView rules (ADR 0019): `compile` and `compile_bundle` now build
  `declarativeNetRequest` rules for `RuleFormat::GeckoExtension`, and per-site
  shields work through them. New `Core::cosmetic_matcher` (also on
  `BrowserCore`): Gecko gets element hiding from the core, so
  `page_cosmetics` answers for Gecko as well as per-request engines. New
  re-exports in `pb-shields`: `MAX_GECKO_RULES`, `MAX_GECKO_REGEX_RULES`,
  `Matcher::cosmetics_only` and `SharedMatcher::clear`.
- Bookmark folders and bookmark files (ADR 0018). New re-exports
  `BookmarkFolder`, `FolderId`, `ImportSummary`, `MAX_FOLDERS`,
  `MAX_FOLDER_DEPTH` and `MAX_IMPORT_BYTES`. New `DataStore` methods:
  `add_bookmark_in`, `update_bookmark`, `move_bookmark`, `bookmarks_in`,
  `bookmark_count`, `create_folder`, `rename_folder`, `move_folder`,
  `remove_folder`, `folders`, `export_bookmarks_html` and
  `import_bookmarks_html`. `StoreError` gained `TooManyFolders`,
  `UnknownFolder`, `FolderCycle`, `TooDeep`, `AlreadyBookmarked`,
  `TooLarge` and `NotWebUrl`. Breaking: bookmarks must be `http(s)`
  addresses (`add_bookmark` now refuses others with `NotWebUrl`); `Bookmark` gained `folder`, and
  `DataStore::bookmarks` takes `&mut self`. Migration: construct
  `Bookmark` with `folder: None`, and hold the store mutably, as
  `history` already needs. The database moves to schema version 4 on
  open; it seals bookmark times and order.
- Initial `Core` facade: `new`, `dispatch`, `snapshot`, `blocking_strategy`.
- `dispatch` is atomic: on any error the state is unchanged and tabs opened
  for the failed command are closed.
- Navigation URLs must be `http(s)`; `http` is upgraded to `https` when
  `https_only` is on.
- `Core::new` takes the shields target as `Arc<dyn ShieldsTarget>` so the
  core can apply rule updates later (was `&dyn ShieldsTarget`).
- Content blocking: `compile` (run off the UI thread), `Core::install_rules`,
  `Core::check_request` and `Core::request_matcher`. New re-exports:
  `Compiled`, `Decision`, `FilterList`, `Matcher`, `RequestInfo`,
  `ResourceType`, `SharedMatcher`, `ShieldsError`. `request_matcher` returns a
  `SharedMatcher` that sees later rule updates.
- Navigation: `Command::GoBack`, `GoForward`, `Reload`, `Stop`,
  `ReopenClosedTab`, `CloseAllPrivateTabs`, `DiscardTab`,
  `DiscardBackgroundTabs` and `RestoreTabs`. `Core::on_memory_pressure`.
- Engine events: `Core::handle_engine_event(EngineEvent)`; tabs now carry
  `title`, `loading`, `progress`, `can_go_back`, `can_go_forward`,
  `blocked_count` and `discarded`. `EnginePort` gained `go_back`,
  `go_forward`, `reload`, `stop` and `apply_privacy` (breaking for
  adapters; pre-1.0).
- `BrowserState::tabs()` returns `&[Arc<Tab>]` so snapshots are O(1)
  (breaking: was `&[Tab]`; field access is unchanged through `Deref`).
  New `BrowserState::tab`, `active_tab` and `can_reopen_closed_tab`.
- Address bar: `Core::submit_address_bar`, `Core::classify_address_bar`,
  `AddressInput`, `SearchEngine`; `PrivacyPolicy` gained `search_engine`.
- Engine privacy settings: `Core::new` and `Core::set_policy` call
  `EnginePort::apply_privacy`. New `Core::policy`.
- Per-site shields: `Core::set_site_shields`, `set_site_exceptions`,
  `site_exceptions`, `shields_status` (`ShieldsStatus`), `SiteExceptions`.
- Settings: `Core::settings`, `export_settings`, `import_settings`,
  `Settings`. Session: `Core::export_session`, `restore_session`.
- Errors: `Error::Data(DataError)`, `Error::NotAWebPage`; re-exports
  `PrivacyError` and `StateError`.

- Re-exports `PortError`, `RuleFormat` and `RulePayload` for the bindings
  crate `pb-ffi` (ADR 0005), which shells now use instead of `pb-api`.
- A tab opened with a URL starts with `loading = true`.
- History and bookmarks (ADR 0006): re-exports `DataStore`, `HistoryUpdate`,
  `HistoryEntry`, `Bookmark`, `Suggestion`, `StoreError`, `MAX_HISTORY` and
  `MAX_BOOKMARKS`. New `Core::take_history_updates` and
  `MAX_PENDING_HISTORY`. New `Error::Store`.
- Burn: `Command::Burn`, `Core::burn` and `Error::BurnIncomplete`. `EnginePort` gained
  `clear_website_data`, and `PlatformPort` gained `fill_random` (breaking
  for adapters; pre-1.0). Re-exports `PlatformPort` and `SecureStore`.
- Signed list updates (ADR 0007): `compile_bundle`, `CompiledBundle`,
  `Core::install_bundle`, `Core::rules_version`,
  `Core::restore_rules_version`, `Core::min_bundle_version`, `TrustedKeys`,
  `verify_bundle`, `VerifiedBundle`, `bundle_body`,
  `bundle_signing_message`, `MAX_BUNDLE_BYTES` and `MAX_TRUSTED_KEYS`. New
  `ShieldsError` variants `BundleTooLarge`, `BundleMalformed`,
  `BadSignature`, `StaleBundle` and `InvalidTrustedKey`.
- Cosmetic filtering (ADR 0008): `Core::page_cosmetics`, `PageCosmetics`,
  `SharedMatcher::page_cosmetics` and `generic_cosmetics`,
  `MAX_COSMETIC_NAMES`, `MAX_COSMETIC_NAME_BYTES`.
- Cookie-banner lists: `ListCategory`. `bundle_body` takes
  `(ListCategory, &str)` pairs, `VerifiedBundle::lists` holds them too, and
  `VerifiedBundle::select` picks lists for the settings. `compile_bundle`
  now takes a `BundleRequest` from `Core::bundle_request` (breaking;
  pre-1.0). New `Core::rules_need_rebuild`. `PrivacyPolicy` gained
  `hide_cookie_banners` (default on) and `clear_on_exit` (default off).
- Lifecycle: `Core::on_exit` (`ExitPlan`) and `Core::on_launch`
  (`LaunchPlan`).
- Fingerprinting protection (ADR 0009): `Core::start_fingerprinting`,
  `Core::fingerprint_plan` and `FingerprintPlan`. `PrivacyPolicy` gained
  `block_fingerprinting` (default on). New errors
  `Error::FingerprintingNotStarted` and `Error::InvalidInput`.
- Breakage reports (ADR 0009): `Core::breakage_report`, `BreakageKind`,
  `BreakageReport`, `REPORT_VERSION` and `MAX_APP_VERSION_BYTES`.
- Sealed files (ADR 0010): re-exports `FileSealer`, `SealedKind` and
  `MAX_SEALED_BYTES` from `pb-data`, for encrypting the session and
  settings files. MSRV is now Rust 1.89.
- History retention (ADR 0011): `PrivacyPolicy::history_retention`
  (`HistoryRetention`, default 90 days; settings files gain
  `history_retention`, older files get the default),
  `PrivacyPolicy::shortens_history_retention`, `Core::history_max_age_ms`,
  and `LaunchPlan::expire_history_older_than_ms`. The new fields break code
  that builds a `PrivacyPolicy` or `LaunchPlan` without `..Default` (pre-1.0). Re-exports
  `HistoryRange` for `DataStore::clear_history_range`; `DataStore` also
  gains `expire_history`. Stored visit and bookmark times are rounded to
  the hour (database schema 2, upgraded in place).
- Scriptlets (ADR 0012): `Core::page_script(top_url, frame_url)`; bundles may carry
  `ListCategory::Resources` (new variant: breaking for exhaustive
  matches, pre-1.0). `ShieldsError::ResourcesMalformed`. `pb-shields` adds
  `PageScripts`, `Resources` and their limits.
- Load errors and the HTTPS-only fallback (ADR 0013):
  `EngineEvent::LoadFailed` with `LoadError` codes (re-exported), and
  `Tab::load_error` (new variant and field: breaking for exhaustive matches
  and struct literals, pre-1.0). `Core::error_page` returns an `ErrorPage`
  with `ErrorAction`s; `Core::continue_over_http` and
  `Error::NoHttpFallback`; `MAX_HTTP_SITES`. Failed pages no longer queue
  history visits.
- Redirect stand-ins (ADR 0014): `Decision::Redirect(data_url)` and
  `Decision::blocks()` (`Decision` is no longer `Copy`; breaking for
  exhaustive matches, pre-1.0). Per-request matchers built by
  `compile_bundle` serve the bundle's stand-ins; `pb-shields` adds
  `Redirects`, `Matcher::with_redirects` and
  `VerifiedBundle::redirects`. The WebKit compiler now keeps `redirect=`
  rules as block rules (they used to be dropped).
- Site permissions (ADR 0015): `Core::permission_prompt`,
  `answer_permission`, `permission_sites`, `site_permissions`,
  `set_site_permission`, `forget_site_permissions`; `PermissionPrompt`,
  `PermissionAnswer`, and re-exports `Permission`, `PermissionChoice`,
  `SitePermissions`, `MAX_PERMISSION_SITES`. `Settings` gains
  `site_permissions` (breaking for struct literals, pre-1.0).
  `Error::PermissionSiteChanged`; `PrivacyError::TooManySites`. Burn now
  also forgets remembered permissions; `ExitPlan` and `LaunchPlan` gain
  `save_settings` (breaking for struct literals, pre-1.0).
- History privacy (ADR 0016): visit counts and visit order are sealed in
  the history file. New `DataStore::compact`, which shells run once a day
  in the background. `DataStore::history` now takes `&mut self`, so it
  can cache the visit order (breaking, pre-1.0).
- Link cleaning from filter lists (ADR 0017): `Core::clean_link`; page
  addresses the core loads lose the lists' `$removeparam` parameters.
  `pb-shields` adds `ParamRules` and `MAX_PARAM_RULES`.
