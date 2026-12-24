import SwiftUI

struct HomeView: View {
    @EnvironmentObject private var store: Store

    var body: some View {
        NavigationStack {
            Group {
                if store.rows.isEmpty && store.watching.isEmpty {
                    Message(icon: "puzzlepiece.extension", title: "Nothing here yet", text: "Install an addon in the Addons tab to fill this page.")
                } else {
                    ScrollView {
                        LazyVStack(alignment: .leading, spacing: 24) {
                            if !store.watching.isEmpty { ContinueWatching() }
                            ForEach(store.rows) { CatalogRow(row: $0) }
                        }
                        .padding(.vertical)
                    }
                    .refreshable { await store.reload() }
                }
            }
            .navigationTitle("Home")
            .navigationDestination(for: Title.self) { DetailView(title: $0) }
        }
    }
}

private struct ContinueWatching: View {
    @EnvironmentObject private var store: Store

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Continue Watching").font(.headline).padding(.horizontal)
            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(alignment: .top, spacing: 12) {
                    ForEach(store.watching) { p in
                        Button { Task { await store.resume(p) } } label: {
                            VStack(alignment: .leading, spacing: 6) {
                                Poster(url: p.poster, name: p.title)
                                ProgressView(value: p.fraction)
                                Text(p.title).font(.caption).lineLimit(1)
                            }
                            .frame(width: 120)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Resume \(p.title)")
                        .contextMenu {
                            Button("Remove", systemImage: "trash", role: .destructive) { Task { await store.forget(p) } }
                        }
                    }
                }
                .padding(.horizontal)
            }
        }
    }
}

private struct CatalogRow: View {
    @EnvironmentObject private var store: Store
    let row: HomeRow
    @State private var titles: [Title]?
    @State private var error: String?
    @State private var ended = false
    @State private var loading = false

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            VStack(alignment: .leading, spacing: 2) {
                Text(row.name).font(.headline)
                Text("\(row.kind.capitalized) · \(row.addonName)").font(.caption).foregroundStyle(.secondary)
            }
            .padding(.horizontal)
            if let titles {
                ScrollView(.horizontal, showsIndicators: false) {
                    LazyHStack(alignment: .top, spacing: 12) {
                        ForEach(Array(titles.enumerated()), id: \.offset) { i, title in
                            TitleCard(title: title).frame(width: 120)
                                .onAppear { if i == titles.count - 1 { Task { await more() } } }
                        }
                    }
                    .padding(.horizontal)
                }
            } else if let error {
                Button { Task { self.error = nil; await more() } } label: {
                    Label("\(error) Tap to retry.", systemImage: "arrow.clockwise").font(.footnote)
                }
                .padding(.horizontal)
            } else {
                ProgressView().frame(maxWidth: .infinity, minHeight: 180)
            }
        }
        .task { if titles == nil { await more() } }
    }

    private func more() async {
        guard let engine = store.engine, !loading, !ended, titles == nil || row.paged else { return }
        loading = true
        defer { loading = false }
        do {
            let page: [Title] = try await engine.call("catalog", ["addon": row.addon, "kind": row.kind, "id": row.catalog, "skip": titles?.count ?? 0])
            // An addon that ignores `skip` sends the first page again.
            let known = Set(titles ?? [])
            let new = page.filter { !known.contains($0) }
            ended = new.isEmpty
            titles = (titles ?? []) + new
        } catch {
            // A failed later page keeps what is shown.
            if titles == nil { self.error = error.localizedDescription }
        }
    }
}
