import SwiftUI

struct SearchView: View {
    @EnvironmentObject private var store: Store
    @State private var query = ""
    @State private var results: [Title]?
    @State private var error: String?

    var body: some View {
        NavigationStack {
            Group {
                if let error {
                    Message(icon: "exclamationmark.triangle", title: "Search failed", text: error)
                } else if let results, results.isEmpty {
                    Message(icon: "magnifyingglass", title: "No results", text: "No installed addon has a match for “\(query)”.")
                } else {
                    ScrollView {
                        LazyVGrid(columns: [GridItem(.adaptive(minimum: 105), spacing: 12)], spacing: 16) {
                            ForEach(Array((results ?? []).enumerated()), id: \.offset) { TitleCard(title: $1) }
                        }
                        .padding()
                    }
                }
            }
            .navigationTitle("Search")
            .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Movies and series")
            .navigationDestination(for: Title.self) { DetailView(title: $0) }
            // Restarted, and so cancelled, on every keystroke.
            .task(id: query) { await search() }
        }
    }

    private func search() async {
        let wanted = query.trimmingCharacters(in: .whitespaces)
        guard wanted.count > 1, let engine = store.engine else { results = nil; error = nil; return }
        try? await Task.sleep(nanoseconds: 400_000_000)
        guard !Task.isCancelled else { return }
        do {
            let found: [Title] = try await engine.call("search", ["query": wanted])
            guard !Task.isCancelled else { return }
            (results, error) = (found, nil)
        } catch {
            if !Task.isCancelled { self.error = error.localizedDescription }
        }
    }
}
