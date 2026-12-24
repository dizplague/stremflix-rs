import SwiftUI

@main
struct StremflixApp: App {
    @StateObject private var store = Store()

    var body: some Scene {
        WindowGroup {
            RootView()
                .environmentObject(store)
                .preferredColorScheme(.dark)
                .task { await store.start() }
        }
    }
}

struct RootView: View {
    @EnvironmentObject private var store: Store
    /// A stremio:// link waiting for the user's yes: any web page can open one.
    @State private var link: URL?

    var body: some View {
        content
            .onOpenURL { link = $0 }
            .alert("Install this addon?", isPresented: .init(get: { link != nil && store.engine != nil }, set: { if !$0 { link = nil } }), presenting: link) { url in
                Button("Install") { install(url) }
                Button("Cancel", role: .cancel) {}
            } message: { Text($0.absoluteString) }
            .alert("Something went wrong", isPresented: .init(get: { store.problem != nil }, set: { if !$0 { store.problem = nil } })) {
                Button("OK") {}
            } message: { Text(store.problem ?? "") }
            .fullScreenCover(item: $store.playing, onDismiss: { Task { await store.reload() } }) { PlayerScreen(playback: $0) }
    }

    @ViewBuilder private var content: some View {
        if let error = store.startError {
            Message(icon: "exclamationmark.triangle", title: "Stremflix couldn't start", text: error)
        } else if store.engine == nil {
            ProgressView()
        } else {
            TabView {
                HomeView().tabItem { Label("Home", systemImage: "house") }
                SearchView().tabItem { Label("Search", systemImage: "magnifyingglass") }
                AddonsView().tabItem { Label("Addons", systemImage: "puzzlepiece.extension") }
            }
        }
    }

    private func install(_ url: URL) {
        Task {
            do { try await store.addAddon(url.absoluteString) } catch { store.problem = error.localizedDescription }
        }
    }
}
