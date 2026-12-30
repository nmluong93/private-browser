import CoreBindings
import SwiftUI

/// History or bookmarks beside the page.
struct SidePanel: View {
    @Environment(Browser.self) private var browser
    let kind: Panel
    @State private var rows: [Row]?
    @State private var limit = Self.page

    private static let page: UInt32 = 100

    struct Row: Identifiable, Equatable {
        let url: String
        let title: String?
        var id: String { url }
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text(kind == .history ? "History" : "Bookmarks").font(.headline)
                Spacer()
                BarButton("Close", "xmark") { browser.panel = nil }
            }
            .padding(Space.small)
            Divider()
            content
        }
        .task(id: "\(kind) \(limit) \(browser.revision)") { await load() }
        .onChange(of: kind) { limit = Self.page }
    }

    @ViewBuilder private var content: some View {
        if let rows, rows.isEmpty {
            Text(kind == .history ? "No history" : "No bookmarks yet")
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if let rows {
            List {
                ForEach(rows) { row in
                    RowView(row: row, open: { browser.open(row.url) }, delete: { delete(row) })
                }
                if rows.count == Int(limit) {
                    Button("Show More") { limit += Self.page }
                }
            }
            .listStyle(.plain)
            .scrollContentBackground(.hidden)
        } else {
            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private func load() async {
        let kind = kind
        let limit = limit
        let found = await browser.withData { data -> [Row] in
            switch kind {
            case .history:
                try data.history(limit: limit, offset: 0).map { Row(url: $0.url, title: $0.title) }
            case .bookmarks:
                try data.bookmarks().prefix(Int(limit)).map { Row(url: $0.url, title: $0.title) }
            }
        }
        if !Task.isCancelled { rows = found ?? [] }
    }

    private func delete(_ row: Row) {
        Task {
            if kind == .bookmarks {
                await browser.setBookmark(row.url, title: nil, on: false)
            } else {
                _ = await browser.withData { try $0.deleteHistory(url: row.url) }
            }
            await load()
        }
    }
}

private struct RowView: View {
    let row: SidePanel.Row
    let open: () -> Void
    let delete: () -> Void

    var body: some View {
        let host = displayHost(url: row.url) ?? ""
        HStack {
            Button(action: open) {
                VStack(alignment: .leading) {
                    Text(row.title ?? host).lineLimit(1)
                    Text(host).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            Button(action: delete) { Image(systemName: "trash") }
                .buttonStyle(.borderless)
                .accessibilityLabel("Delete \(row.title ?? host)")
        }
    }
}
