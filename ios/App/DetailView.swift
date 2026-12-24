import SwiftUI

struct DetailView: View {
    @EnvironmentObject private var store: Store
    let title: Title
    @State private var meta: Meta?
    @State private var metaError: String?
    @State private var season: Int?

    var body: some View {
        List {
            Section {
                HStack(alignment: .top, spacing: 16) {
                    Poster(url: meta?.poster ?? title.poster, name: title.name).frame(width: 110)
                    VStack(alignment: .leading, spacing: 6) {
                        Text(meta?.name ?? title.name).font(.title3.bold())
                        Text(facts).font(.footnote).foregroundStyle(.secondary)
                        if let g = meta?.genres, !g.isEmpty { Text(g.joined(separator: ", ")).font(.footnote).foregroundStyle(.secondary) }
                    }
                }
                if let d = meta?.description { Text(d).font(.subheadline) }
            }
            .listRowSeparator(.hidden)
            if let episodes = meta?.videos, !episodes.isEmpty {
                episodeList(episodes)
            } else if meta != nil || metaError != nil {
                // Without a description, the title's own id still finds a movie's streams.
                StreamSection(kind: title.kind, videoID: title.id, name: title.name, poster: title.poster)
            } else {
                ProgressView().frame(maxWidth: .infinity)
            }
        }
        .listStyle(.plain)
        .navigationTitle(title.name)
        .navigationBarTitleDisplayMode(.inline)
        .task { await load() }
    }

    private var facts: String {
        [meta?.releaseInfo, meta?.runtime, meta?.imdbRating.map { "★ \($0)" }].compactMap { $0 }.joined(separator: " · ")
    }

    @ViewBuilder private func episodeList(_ all: [Episode]) -> some View {
        let seasons = Array(Set(all.map { $0.season ?? 0 })).sorted()
        // Season 0 holds specials.
        let shown = season ?? seasons.first { $0 > 0 } ?? seasons[0]
        Section {
            if seasons.count > 1 {
                Picker("Season", selection: .init(get: { shown }, set: { season = $0 })) {
                    ForEach(seasons, id: \.self) { Text($0 == 0 ? "Specials" : "Season \($0)").tag($0) }
                }
            }
            ForEach(all.filter { ($0.season ?? 0) == shown }.sorted { ($0.episode ?? 0) < ($1.episode ?? 0) }) { e in
                NavigationLink(e.label) {
                    List { StreamSection(kind: title.kind, videoID: e.id, name: "\(title.name) · \(e.label)", poster: title.poster) }
                        .listStyle(.plain)
                        .navigationTitle(e.label)
                        .navigationBarTitleDisplayMode(.inline)
                }
            }
        }
    }

    private func load() async {
        guard meta == nil, let engine = store.engine else { return }
        do {
            meta = try await engine.call("meta", ["kind": title.kind, "id": title.id])
        } catch {
            metaError = error.localizedDescription
        }
    }
}

private struct StreamSection: View {
    @EnvironmentObject private var store: Store
    let kind: String
    let videoID: String
    let name: String
    let poster: String?
    @State private var list: StreamList?
    @State private var error: String?

    var body: some View {
        Section("Streams") {
            if let list {
                if list.streams.isEmpty { Text("No streams found.").foregroundStyle(.secondary) }
                ForEach(Array(list.streams.enumerated()), id: \.offset) { _, s in
                    Button { play(s) } label: { row(s) }
                        .buttonStyle(.plain)
                }
                ForEach(list.errors, id: \.addon) { Text("\($0.addon): \($0.error)").font(.footnote).foregroundStyle(.secondary) }
            } else if let error {
                Text(error).foregroundStyle(.secondary)
            } else {
                ProgressView().frame(maxWidth: .infinity)
            }
        }
        .task { await load() }
    }

    private func row(_ s: StreamItem) -> some View {
        HStack(spacing: 12) {
            Image(systemName: s.torrent ? "arrow.triangle.branch" : "play.fill").foregroundStyle(.tint).frame(width: 24)
            VStack(alignment: .leading, spacing: 3) {
                Text(s.name ?? s.addon).font(.subheadline.bold())
                if let t = s.title { Text(t).font(.footnote).foregroundStyle(.secondary) }
                if let size = s.size { Text(size, format: .byteCount(style: .file)).font(.caption).foregroundStyle(.secondary) }
            }
            Spacer(minLength: 0)
        }
        .contentShape(Rectangle())
    }

    private func play(_ s: StreamItem) {
        store.playing = Playback(kind: kind, videoID: videoID, title: name, poster: poster, source: s.source, headers: s.headers, start: store.savedPosition(kind: kind, id: videoID))
    }

    private func load() async {
        guard list == nil, let engine = store.engine else { return }
        do { list = try await engine.call("streams", ["kind": kind, "id": videoID]) } catch { self.error = error.localizedDescription }
    }
}
