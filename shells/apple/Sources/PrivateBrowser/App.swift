import AppKit
import SwiftUI

@main
struct PrivateBrowserApp: App {
    @NSApplicationDelegateAdaptor private var delegate: AppDelegate

    var body: some Scene {
        Window("Private Browser", id: "browser") {
            BrowserWindow()
                .environment(delegate.browser)
        }
        .windowStyle(.hiddenTitleBar)
        .defaultSize(width: 1200, height: 800)
        .commands { BrowserCommands(browser: delegate.browser) }

        Settings {
            SettingsView().environment(delegate.browser)
        }
    }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    let browser: Browser = {
        let support = FileManager.default.urls(
            for: .applicationSupportDirectory, in: .userDomainMask
        ).first ?? FileManager.default.homeDirectoryForCurrentUser
        let resources = Bundle.main.resourceURL ?? Bundle.main.bundleURL
        return Browser(
            folder: support.appendingPathComponent("Private Browser"),
            lists: resources.appendingPathComponent("filters"),
            dangerousSites: resources.appendingPathComponent("dangerous-sites.bin")
        )
    }()

    func applicationWillFinishLaunching(_ notification: Notification) {
        // macOS would offer tabs of its own and keep window titles on disk.
        NSWindow.allowsAutomaticWindowTabbing = false
        Storage.keepWebsiteDataOutOfBackups()
        UserDefaults.standard.set(false, forKey: "NSQuitAlwaysKeepsWindows")
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        Task { await browser.start() }
    }

    func application(_ application: NSApplication, open urls: [URL]) {
        // The core refuses anything that is not a web address.
        urls.prefix(20).forEach { browser.openLink($0.absoluteString) }
    }

    func applicationDidBecomeActive(_ notification: Notification) { browser.onForeground() }

    func applicationDidResignActive(_ notification: Notification) { browser.onBackground() }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        Task {
            await browser.onExit()
            sender.reply(toApplicationShouldTerminate: true)
        }
        return .terminateLater
    }
}
