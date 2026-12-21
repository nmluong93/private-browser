# UX and UI checklist

The rules in `CLAUDE.md` are the summary. This is the checklist the
`code-reviewer` agent and human reviewers apply to any change the user can
see or interact with.

## Platform conventions

- [ ] iOS/macOS follow Apple's Human Interface Guidelines; Android follows
      Material 3. System controls, gestures (swipe back, pull to refresh,
      long-press menus), fonts and navigation are used as the platform intends.
- [ ] macOS: menu bar commands and standard shortcuts (Cmd-T, Cmd-W,
      Cmd-Shift-T, Cmd-L, Cmd-R, Cmd-F), resizable windows, keyboard focus.
- [ ] Phones: address bar and main actions within thumb reach; chrome
      collapses on scroll and returns on scroll up.

## Responsiveness

- [ ] Visible feedback within 100 ms for every input; progress indicator for
      anything over ~300 ms; page load progress always visible.
- [ ] Animations are short (about 200-300 ms), interruptible, and disabled or
      simplified with Reduce Motion.
- [ ] No layout jumps when content or chrome loads.

## Accessibility

- [ ] Every interactive element has a label, role and (if useful) hint;
      decorative images are hidden from assistive tech.
- [ ] Works with VoiceOver and TalkBack in a sensible focus order.
- [ ] Text scales with Dynamic Type / font scale up to the largest sizes
      without clipping or overlap.
- [ ] Contrast at least 4.5:1 for text, 3:1 for icons and large text; state
      is never shown by color alone.
- [ ] Touch targets at least 44x44 pt (iOS) / 48x48 dp (Android).
- [ ] Automated accessibility audit runs in UI tests.

## Privacy and trust

- [ ] Shield state (on/off, blocked count) is visible from the main UI and
      can be changed per site in at most two taps.
- [ ] Private tabs are visually distinct (color, icon, label) everywhere,
      including the tab switcher.
- [ ] No dark patterns: privacy-reducing options are never the default,
      never visually emphasized, never pre-ticked; declining is as easy as
      accepting; no repeated nagging.
- [ ] Copy is plain and honest; no fear-based or misleading wording.
- [ ] Permission prompts appear only when the user starts the feature that
      needs them, with a short explanation first.

## States and errors

- [ ] Loading, empty, error, offline and very-long-content states are
      designed for every screen.
- [ ] Error messages say what happened and what the user can do, without
      technical jargon or user data.
- [ ] Closing tabs is undoable (snackbar/toast or "Reopen closed tab"); private
      tabs are not restorable by design. "Burn" asks for one clear confirmation.

## Visual consistency

- [ ] Colors, spacing, radii, type and icons come from design tokens; no
      hard-coded values in views.
- [ ] Light and dark themes both checked; system theme followed by default.
- [ ] Icons use the platform set (SF Symbols, Material Symbols).

## Localization

- [ ] All user-facing text in resource files with translator comments; no
      string concatenation for sentences (use formatted strings and plurals).
- [ ] Layouts survive 40% longer text and right-to-left languages.
- [ ] Dates, numbers and units use locale formatters.

## First run and settings

- [ ] First run is short: at most a search-engine choice and an optional
      default-browser prompt. Browsing works without any setup.
- [ ] Settings use plain names grouped by user goal; the most private option
      is the default.

## Tests and evidence

- [ ] Logic behind UI decisions (badge counts, focus, undo) is in the core and
      unit tested.
- [ ] UI tests cover critical flows: open a page, tabs, private mode, shields
      toggle, burn.
- [ ] PR includes screenshots or a short recording in light and dark mode for
      visual changes.
