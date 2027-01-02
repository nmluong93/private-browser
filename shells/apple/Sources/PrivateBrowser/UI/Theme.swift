import CoreBindings
import SwiftUI

/// Spacing and sizes; views use these, never numbers of their own.
enum Space {
    static let tiny: CGFloat = 4
    static let small: CGFloat = 8
    static let medium: CGFloat = 16
    static let large: CGFloat = 32
    static let corner: CGFloat = 8
    static let control: CGFloat = 28
    static let tabRow: CGFloat = 40
    static let toolbar: CGFloat = 44
    /// Room for the window's own buttons.
    static let windowButtons: CGFloat = 78
    static let tabMin: CGFloat = 90
    static let tabMax: CGFloat = 220
    static let panel: CGFloat = 320
    static let text: CGFloat = 460
    static let symbol: CGFloat = 48
}

/// The window's colors. Private tabs are always dark violet, whatever the
/// system theme.
struct Theme {
    let accent: Color
    let bar: Color
    let page: Color
    let field: Color

    static let normal = Theme(
        accent: Color(nsColor: NSColor(name: nil) { look in
            look.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
                ? NSColor(red: 0.30, green: 0.85, blue: 0.87, alpha: 1)
                : NSColor(red: 0, green: 0.41, blue: 0.43, alpha: 1)
        }),
        bar: Color(nsColor: .windowBackgroundColor),
        page: Color(nsColor: .textBackgroundColor),
        field: Color(nsColor: .quaternarySystemFill)
    )
    static let privateTabs = Theme(
        accent: Color(red: 0.85, green: 0.73, blue: 1),
        bar: Color(red: 0.16, green: 0.12, blue: 0.20),
        page: Color(red: 0.11, green: 0.07, blue: 0.15),
        field: Color(red: 0.24, green: 0.20, blue: 0.29)
    )
}

extension ThemeKind {
    /// Nil follows the system.
    var colorScheme: ColorScheme? {
        switch self {
        case .system: nil
        case .light: .light
        case .dark: .dark
        }
    }
}

extension EnvironmentValues {
    @Entry var theme = Theme.normal
}

/// A square toolbar button with a symbol.
struct BarButton: View {
    let title: LocalizedStringKey
    let symbol: String
    let action: () -> Void

    init(_ title: LocalizedStringKey, _ symbol: String, action: @escaping () -> Void) {
        self.title = title
        self.symbol = symbol
        self.action = action
    }

    var body: some View {
        Button(action: action) {
            Image(systemName: symbol)
                .frame(width: Space.control, height: Space.control)
                .contentShape(Rectangle())
        }
        .buttonStyle(.borderless)
        .help(title)
        .accessibilityLabel(Text(title))
    }
}
