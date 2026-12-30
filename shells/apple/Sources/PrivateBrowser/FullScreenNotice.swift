import AppKit
import SwiftUI

/// Names the site for a moment, above the page that fills the screen.
@MainActor
enum FullScreenNotice {
    private static var panel: NSPanel?

    static func show(_ text: String, on screen: NSScreen) {
        panel?.close()
        let view = NSHostingView(
            rootView: Text(text)
                .padding(.horizontal, Space.medium)
                .padding(.vertical, Space.small)
                .background(.regularMaterial, in: Capsule())
        )
        let size = view.fittingSize
        let place = NSRect(
            x: screen.frame.midX - size.width / 2,
            y: screen.frame.maxY - size.height - 2 * Space.large,
            width: size.width, height: size.height
        )
        let shown = NSPanel(
            contentRect: place, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered,
            defer: false
        )
        shown.isReleasedWhenClosed = false
        shown.isOpaque = false
        shown.backgroundColor = .clear
        shown.ignoresMouseEvents = true
        shown.level = .screenSaver
        shown.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        shown.contentView = view
        shown.orderFrontRegardless()
        panel = shown
        AccessibilityNotification.Announcement(text).post()
        Task {
            try? await Task.sleep(for: .seconds(5))
            shown.close()
            if panel === shown { panel = nil }
        }
    }
}
