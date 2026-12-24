import Foundation

struct Addon: Decodable, Identifiable {
    let url: String
    let name: String
    let version: String
    let description: String?
    let streams: Bool
    var id: String { url }
}

struct HomeRow: Decodable, Identifiable {
    let addon: String
    let addonName: String
    let kind: String
    let catalog: String
    let name: String
    let paged: Bool
    var id: String { "\(addon)|\(kind)|\(catalog)" }

    enum CodingKeys: String, CodingKey { case addon, addonName, kind, catalog = "id", name, paged }
}

/// A title in a catalog or search result.
struct Title: Decodable, Hashable {
    let id: String
    let kind: String
    let name: String
    let poster: String?

    enum CodingKeys: String, CodingKey { case id, kind = "type", name, poster }
}

struct Meta: Decodable {
    let name: String
    let poster: String?
    let background: String?
    let description: String?
    let releaseInfo: String?
    let runtime: String?
    let imdbRating: String?
    let genres: [String]
    let videos: [Episode]
}

struct Episode: Decodable, Identifiable, Hashable {
    let id: String
    let title: String?
    let season: Int?
    let episode: Int?

    var label: String {
        let number = episode.map { "\($0). " } ?? ""
        return number + (title ?? "Episode")
    }
}

struct StreamList: Decodable {
    struct Failure: Decodable { let addon: String; let error: String }
    let streams: [StreamItem]
    let errors: [Failure]
}

struct StreamItem: Decodable {
    struct Header: Decodable { let name: String; let value: String }
    let addon: String
    let name: String?
    let title: String?
    let torrent: Bool
    let source: String
    let headers: [Header]
    let size: Int64?
}

struct Progress: Decodable, Identifiable {
    let kind: String
    let videoID: String
    let title: String
    let source: String
    let position: Double
    let duration: Double
    let poster: String?
    var id: String { "\(kind):\(videoID)" }
    var fraction: Double { duration > 0 ? min(position / duration, 1) : 0 }

    enum CodingKeys: String, CodingKey { case kind, videoID = "id", title, source, position, duration, poster }
}

/// What the player is asked to play. `id` is the movie's id, or the episode's video id.
struct Playback: Identifiable {
    let kind: String
    let videoID: String
    let title: String
    let poster: String?
    let source: String
    let headers: [StreamItem.Header]
    let start: Double
    var id: String { "\(kind):\(videoID):\(source)" }
}
