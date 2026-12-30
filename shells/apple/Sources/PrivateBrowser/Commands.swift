import CoreBindings
import SwiftUI

/// The menu bar, with the shortcuts Mac browsers share.
struct BrowserCommands: Commands {
    let browser: Browser

    private var tab: UInt64? { browser.snapshot.active }
    private var hasPage: Bool { browser.active?.url != nil }

    var body: some Commands {
        CommandGroup(replacing: .newItem) {
            Button("New Tab") { browser.newTab(private: false) }.keyboardShortcut("t")
            Button("New Private Tab") { browser.newTab(private: true) }
                .keyboardShortcut("n", modifiers: [.command, .shift])
            Button("Open Address…") { browser.editAddress() }.keyboardShortcut("l")
            Divider()
            Button("Reopen Closed Tab") { browser.dispatch(.reopenClosedTab) }
                .keyboardShortcut("t", modifiers: [.command, .shift])
                .disabled(!browser.snapshot.canReopenClosedTab)
        }
        CommandGroup(replacing: .saveItem) {
            Button("Close Tab") { closeTab() }.keyboardShortcut("w")
        }
        CommandGroup(replacing: .printItem) {
            Button("Print…") { printPage() }.keyboardShortcut("p").disabled(!hasPage)
        }
        CommandGroup(after: .pasteboard) {
            Divider()
            Button("Find in Page…") { browser.openFind() }.keyboardShortcut("f").disabled(!hasPage)
            Button("Find Next") { withTab { .findNext(tab: $0) } }.keyboardShortcut("g")
                .disabled(browser.active?.find == nil)
            Button("Find Previous") { withTab { .findPrevious(tab: $0) } }
                .keyboardShortcut("g", modifiers: [.command, .shift])
                .disabled(browser.active?.find == nil)
        }
        CommandGroup(before: .toolbar) {
            Button("Reload Page") { withTab { .reload(tab: $0) } }.keyboardShortcut("r")
                .disabled(!hasPage)
            Button("Stop Loading") { withTab { .stop(tab: $0) } }.keyboardShortcut(".")
                .disabled(browser.active?.loading != true)
            Divider()
            Button("Actual Size") { browser.zoom(.reset) }.keyboardShortcut("0").disabled(!hasPage)
            Button("Zoom In") { browser.zoom(.larger) }.keyboardShortcut("+").disabled(!hasPage)
            Button("Zoom Out") { browser.zoom(.smaller) }.keyboardShortcut("-").disabled(!hasPage)
            Divider()
        }
        CommandMenu("History") {
            Button("Back") { withTab { .goBack(tab: $0) } }.keyboardShortcut("[")
                .disabled(browser.active?.canGoBack != true)
            Button("Forward") { withTab { .goForward(tab: $0) } }.keyboardShortcut("]")
                .disabled(browser.active?.canGoForward != true)
            Divider()
            Button("Show History") { browser.panel = .history }.keyboardShortcut("y")
            Button("Burn Browsing Data…") {
                Task { if await browser.dialogs.confirmBurn() { await browser.burn() } }
            }
            .keyboardShortcut(.delete, modifiers: [.command, .shift])
        }
        CommandMenu("Bookmarks") {
            Button("Add Bookmark") {
                guard let page = browser.active, let url = page.url else { return }
                Task { await browser.setBookmark(url, title: page.title, on: true) }
            }
            .keyboardShortcut("d").disabled(!hasPage)
            Button("Show Bookmarks") { browser.panel = .bookmarks }
                .keyboardShortcut("b", modifiers: [.command, .option])
        }
        CommandMenu("Tabs") {
            Button("Next Tab") { browser.step(1) }.keyboardShortcut(.tab, modifiers: .control)
            Button("Previous Tab") { browser.step(-1) }
                .keyboardShortcut(.tab, modifiers: [.control, .shift])
            Divider()
            ForEach(1..<10) { n in
                Button("Tab \(n)") {
                    let tabs = browser.modeTabs
                    // Nine is the last tab, as in other browsers.
                    guard let to = n == 9 ? tabs.last : tabs.dropFirst(n - 1).first else { return }
                    browser.dispatch(.activateTab(tab: to.id))
                }
                .keyboardShortcut(KeyEquivalent(Character("\(n)")))
            }
        }
    }

    private func withTab(_ command: (UInt64) -> BrowserCommand) {
        if let tab { browser.dispatch(command(tab)) }
    }

    private func closeTab() {
        // Settings, or a window without tabs: close that instead.
        let main = browser.dialogs.window
        if let key = NSApp.keyWindow, key !== main { return key.performClose(nil) }
        if let tab { browser.dispatch(.closeTab(tab: tab)) } else { main?.performClose(nil) }
    }

    private func printPage() {
        guard let tab, let view = browser.engine.view(tab), let window = browser.dialogs.window
        else { return }
        let job = view.printOperation(with: .shared)
        // WebKit prints blank pages unless its print view has a size.
        job.view?.frame = view.bounds
        job.runModal(for: window, delegate: nil, didRun: nil, contextInfo: nil)
    }
}
