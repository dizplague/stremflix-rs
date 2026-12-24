import SwiftUI

/// App-wide state: the engine, what is installed, and what is playing.
@MainActor
final class Store: ObservableObject {
    @Published private(set) var engine: Engine?
    @Published private(set) var startError: String?
    @Published private(set) var addons: [Addon] = []
    @Published private(set) var rows: [HomeRow] = []
    @Published private(set) var watching: [Progress] = []
    @Published var playing: Playback?
    /// Shown as an alert.
    @Published var problem: String?

    func start() async {
        guard engine == nil else { return }
        do {
            engine = try await Task.detached {
                let support = try FileManager.default.url(for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
                var dir = support.appendingPathComponent("Stremflix", isDirectory: true)
                try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
                // Torrent data would otherwise fill the user's iCloud backup.
                var values = URLResourceValues()
                values.isExcludedFromBackup = true
                try? dir.setResourceValues(values)
                return try Engine(directory: dir)
            }.value
            await reload()
        } catch {
            startError = error.localizedDescription
        }
    }

    func reload() async {
        guard let engine else { return }
        do {
            addons = try await engine.call("addons.list")
            rows = try await engine.call("home")
            watching = try await engine.call("progress.list")
        } catch {
            problem = error.localizedDescription
        }
    }

    func addAddon(_ url: String) async throws {
        guard let engine else { return }
        let _: Addon = try await engine.call("addons.add", ["url": url])
        await reload()
    }

    func removeAddon(_ addon: Addon) async {
        await attempt { try await $0.run("addons.remove", ["url": addon.url]) }
        await reload()
    }

    func forget(_ p: Progress) async {
        await attempt { try await $0.run("progress.remove", ["kind": p.kind, "id": p.videoID]) }
        await reload()
    }

    /// Reopens the saved stream. Its request headers aren't saved, so they are looked up again.
    func resume(_ p: Progress) async {
        guard let engine else { return }
        var headers: [StreamItem.Header] = []
        if !p.source.hasPrefix("magnet:") {
            let found: StreamList? = try? await engine.call("streams", ["kind": p.kind, "id": p.videoID])
            headers = found?.streams.first { $0.source == p.source }?.headers ?? []
        }
        playing = Playback(kind: p.kind, videoID: p.videoID, title: p.title, poster: p.poster, source: p.source, headers: headers, start: p.position)
    }

    func savedPosition(kind: String, id: String) -> Double {
        guard let p = watching.first(where: { $0.kind == kind && $0.videoID == id }), p.fraction < 0.95 else { return 0 }
        return p.position
    }

    func save(_ p: Playback, position: Double, duration: Double) async {
        guard let engine, duration > 0 else { return }
        if position / duration >= 0.95 {
            try? await engine.run("progress.remove", ["kind": p.kind, "id": p.videoID])
            return
        }
        var params: [String: Any] = ["kind": p.kind, "id": p.videoID, "title": p.title, "source": p.source, "position": position, "duration": duration]
        params["poster"] = p.poster
        try? await engine.run("progress.save", params)
    }

    private func attempt(_ work: (Engine) async throws -> Void) async {
        guard let engine else { return }
        do { try await work(engine) } catch { problem = error.localizedDescription }
    }
}
