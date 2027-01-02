import AppKit
import CoreBindings
import SwiftUI

/// What the user is typing in the address bar. The core makes the rows.
@MainActor
@Observable
final class AddressModel {
    var text = ""
    var rows: [AddressRowInfo] = []
    /// The highlighted row; the first is what Return does.
    var selected = 0
    var editing = false
    var isOpen: Bool { editing && !rows.isEmpty }

    /// Take over typed text; returns the text with the rest of a known
    /// address, to show selected.
    func typed(_ now: String, in browser: Browser) -> String? {
        let forward = now.count > text.count && now.hasPrefix(text)
        text = now
        selected = 0
        guard !now.isEmpty else {
            rows = []
            return nil
        }
        let info = browser.rows(for: now)
        rows = info.rows
        return forward ? info.completion : nil
    }

    func move(_ by: Int) {
        guard !rows.isEmpty else { return }
        selected = min(max(selected + by, 0), rows.count - 1)
    }

    func open(_ row: AddressRowInfo, in browser: Browser) {
        end()
        switch row {
        case .go(let url), .search(let url), .page(let url, _, _): browser.open(url)
        case .switchToTab(let tab, _, _): browser.dispatch(.activateTab(tab: tab))
        }
    }

    /// Return was pressed with `shown` in the field.
    func submit(_ shown: String, in browser: Browser) {
        if selected > 0, selected < rows.count { return open(rows[selected], in: browser) }
        end()
        browser.submit(shown)
    }

    func end() {
        editing = false
        rows = []
        selected = 0
        text = ""
    }
}

/// The address text field: AppKit's own, because SwiftUI's cannot select or
/// complete text.
struct AddressField: NSViewRepresentable {
    let browser: Browser
    let address: AddressModel
    let tab: UInt64?
    /// The page's full address, shown for editing.
    let url: String
    /// Its host, shown otherwise.
    let host: String
    let placeholder: String
    let focus: Int

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeNSView(context: Context) -> Field {
        let field = Field()
        field.isBordered = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.usesSingleLineMode = true
        field.lineBreakMode = .byTruncatingTail
        field.cell?.isScrollable = true
        field.font = .systemFont(ofSize: NSFont.systemFontSize)
        field.delegate = context.coordinator
        field.isAutomaticTextCompletionEnabled = false
        field.setAccessibilityLabel(String(localized: "Address and search"))
        field.onFocus = { [weak coordinator = context.coordinator, unowned field] in
            coordinator?.begin(field)
        }
        context.coordinator.focus = focus
        context.coordinator.tab = tab
        return field
    }

    func updateNSView(_ field: Field, context: Context) {
        let coordinator = context.coordinator
        coordinator.parent = self
        field.placeholderString = placeholder
        if !address.editing, field.currentEditor() == nil, field.stringValue != host {
            field.stringValue = host
        }
        let asked = coordinator.focus != focus
        let otherTab = coordinator.tab != tab
        coordinator.tab = tab
        if field.currentEditor() != nil, otherTab || !coordinator.isTyping(field) {
            // The field has the keyboard, but what it holds is not what the
            // user typed for this page. After the redraw that brought us here.
            DispatchQueue.main.async { [weak field, weak coordinator] in
                guard let field, let coordinator, field.currentEditor() != nil else { return }
                if asked || !otherTab {
                    coordinator.restart(field)
                } else {
                    coordinator.leave(field)
                }
            }
        }
        if asked {
            coordinator.focus = focus
            // After the redraw that brought us here.
            DispatchQueue.main.async { [weak field] in
                guard let field else { return }
                field.window?.makeFirstResponder(field)
            }
        }
    }

    final class Field: NSTextField {
        var onFocus: (() -> Void)?

        override func becomeFirstResponder() -> Bool {
            guard super.becomeFirstResponder() else { return false }
            onFocus?()
            // The click that focused the field would clear the selection.
            DispatchQueue.main.async { [weak self] in self?.currentEditor()?.selectAll(nil) }
            return true
        }
    }

    @MainActor
    final class Coordinator: NSObject, NSTextFieldDelegate {
        var parent: AddressField
        var focus = 0
        var tab: UInt64?
        /// The address the field started from.
        private var began = ""

        init(_ parent: AddressField) { self.parent = parent }

        /// Whether the user changed the text, or the page is still the one
        /// it is about.
        func isTyping(_ field: Field) -> Bool {
            field.stringValue != began || began == parent.url
        }

        func restart(_ field: Field) {
            parent.address.end()
            begin(field)
            field.currentEditor()?.selectAll(nil)
        }

        func begin(_ field: Field) {
            began = parent.url
            parent.address.editing = true
            parent.address.text = parent.url
            field.stringValue = parent.url
        }

        func controlTextDidChange(_ note: Notification) {
            guard let field = note.object as? Field,
                let editor = field.currentEditor() as? NSTextView, !editor.hasMarkedText()
            else { return }
            let typed = field.stringValue
            guard let whole = parent.address.typed(typed, in: parent.browser),
                whole.count > typed.count, whole.hasPrefix(typed)
            else { return }
            let at = (typed as NSString).length
            field.stringValue = whole
            field.currentEditor()?.selectedRange = NSRange(
                location: at, length: (whole as NSString).length - at
            )
        }

        func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
            let address = parent.address
            switch selector {
            case #selector(NSResponder.moveDown(_:)):
                address.move(1)
            case #selector(NSResponder.moveUp(_:)):
                address.move(-1)
            case #selector(NSResponder.insertNewline(_:)):
                address.submit(textView.string, in: parent.browser)
                leave(control)
            case #selector(NSResponder.cancelOperation(_:)):
                address.end()
                leave(control)
            default:
                return false
            }
            return true
        }

        func controlTextDidEndEditing(_ note: Notification) {
            parent.address.end()
            (note.object as? Field)?.stringValue = parent.host
        }

        func leave(_ control: NSControl) {
            control.window?.makeFirstResponder(nil)
        }
    }
}

struct SuggestionList: View {
    @Environment(Browser.self) private var browser
    @Environment(\.theme) private var theme
    let address: AddressModel

    var body: some View {
        VStack(spacing: 0) {
            ForEach(Array(address.rows.enumerated()), id: \.offset) { at, row in
                Button { address.open(row, in: browser) } label: {
                    RowLabel(row: row, typed: address.text)
                        .padding(.horizontal, Space.medium)
                        .padding(.vertical, Space.small)
                        .background(
                            at == address.selected ? theme.field : .clear,
                            in: RoundedRectangle(cornerRadius: Space.corner)
                        )
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(at == address.selected ? .isSelected : [])
            }
        }
        .padding(Space.tiny)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: Space.corner))
        .overlay(RoundedRectangle(cornerRadius: Space.corner).stroke(.separator))
        .shadow(radius: Space.small)
        .padding(.horizontal, Space.large * 3)
    }
}

private struct RowLabel: View {
    let row: AddressRowInfo
    let typed: String

    var body: some View {
        HStack(spacing: Space.small) {
            Image(systemName: symbol).foregroundStyle(.secondary).accessibilityHidden(true)
            Text(title).lineLimit(1)
            Text(detail).lineLimit(1).foregroundStyle(.secondary)
            Spacer(minLength: 0)
        }
    }

    private var symbol: String {
        switch row {
        case .go: "globe"
        case .search: "magnifyingglass"
        case .switchToTab: "macwindow"
        case .page(_, _, let bookmarked): bookmarked ? "bookmark" : "clock"
        }
    }

    private var title: String {
        switch row {
        case .go, .search: typed
        case .switchToTab(_, let url, let title), .page(let url, let title, _):
            title ?? displayHost(url: url) ?? ""
        }
    }

    private var detail: String {
        switch row {
        case .go: String(localized: "Go to address")
        case .search: String(localized: "Search")
        case .switchToTab: String(localized: "Switch to this tab")
        case .page(let url, _, _): displayHost(url: url) ?? ""
        }
    }
}
