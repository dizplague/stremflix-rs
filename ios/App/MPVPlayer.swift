import AVFoundation
import Libmpv
import SwiftUI

struct Track: Decodable, Identifiable {
    let trackID: Int
    let type: String
    let title: String?
    let lang: String?
    let selected: Bool
    var id: String { "\(type)\(trackID)" }
    var label: String { [lang?.uppercased(), title].compactMap { $0 }.joined(separator: " · ").nonEmpty ?? "Track \(trackID)" }

    enum CodingKeys: String, CodingKey { case trackID = "id", type, title, lang, selected }
}

private extension String {
    var nonEmpty: String? { isEmpty ? nil : self }
}

/// One mpv instance drawing into `layer`. Use on the main thread; mpv is destroyed on its event thread after `close`.
@MainActor
final class MPVPlayer: ObservableObject {
    @Published private(set) var position = 0.0
    @Published private(set) var duration = 0.0
    @Published private(set) var paused = false
    @Published private(set) var buffering = true
    @Published private(set) var ended = false
    @Published private(set) var tracks: [Track] = []
    @Published private(set) var error: String?

    let layer = VideoLayer()
    private var mpv: OpaquePointer?

    func open(url: String, headers: [StreamItem.Header], start: Double) {
        guard mpv == nil, let mpv = mpv_create() else { return }
        self.mpv = mpv
        var wid = Int64(Int(bitPattern: Unmanaged.passUnretained(layer).toOpaque()))
        mpv_set_option(mpv, "wid", MPV_FORMAT_INT64, &wid)
        var options = [
            "vo": "gpu-next", "gpu-api": "vulkan", "gpu-context": "moltenvk", "hwdec": "videotoolbox",
            // Frames are drawn at the layer's orientation; the phone's rotation is the layout's job.
            "video-rotate": "no", "keep-open": "yes", "ytdl": "no",
            // A phone has far less memory than mpv's defaults assume.
            "demuxer-max-bytes": "64MiB", "demuxer-max-back-bytes": "16MiB",
            "subs-match-os-language": "yes",
        ]
        if start > 0 { options["start"] = String(start) }
        // As header_options in src/player.rs: mpv reads `\,` as a comma, which leaves a value's own backslash ambiguous.
        var fields: [String] = []
        for h in headers {
            if h.name.lowercased() == "user-agent" {
                options["user-agent"] = h.value
            } else if !h.value.contains("\\") {
                fields.append("\(h.name): \(h.value.replacingOccurrences(of: ",", with: "\\,"))")
            }
        }
        if !fields.isEmpty { options["http-header-fields"] = fields.joined(separator: ",") }
        for (name, value) in options { mpv_set_option_string(mpv, name, value) }

        guard mpv_initialize(mpv) >= 0 else {
            mpv_terminate_destroy(mpv)
            self.mpv = nil
            error = "The player couldn't start."
            return
        }
        for name in ["time-pos", "duration"] { mpv_observe_property(mpv, 0, name, MPV_FORMAT_DOUBLE) }
        for name in ["pause", "paused-for-cache", "eof-reached"] { mpv_observe_property(mpv, 0, name, MPV_FORMAT_FLAG) }
        mpv_observe_property(mpv, 0, "track-list", MPV_FORMAT_STRING)

        // Holds the layer until mpv, which draws into it, is gone.
        let layer = layer
        let events = Thread { [weak self] in
            Self.readEvents(mpv) { event in Task { @MainActor in self?.handle(event) } }
            withExtendedLifetime(layer) { mpv_terminate_destroy(mpv) }
        }
        events.name = "mpv events"
        events.start()

        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .moviePlayback)
        try? AVAudioSession.sharedInstance().setActive(true)
        command("loadfile", url)
    }

    func fail(_ message: String) { error = message; buffering = false }
    func togglePause() { set("pause", paused ? "no" : "yes") }
    func seek(to seconds: Double) { position = seconds; command("seek", String(seconds), "absolute") }
    func skip(_ seconds: Double) { command("seek", String(seconds), "relative") }
    /// `nil` turns that kind of track off. `type` is `audio` or `sub`.
    func select(_ type: String, _ id: Int?) { set(type == "sub" ? "sid" : "aid", id.map(String.init) ?? "no") }

    /// iOS lets no app draw in the background, so the video track goes off there.
    func enterBackground() { set("pause", "yes"); set("vid", "no") }
    func enterForeground() { set("vid", "auto") }

    func close() {
        guard mpv != nil else { return }
        // Ends readEvents, which then frees mpv.
        command("quit")
        mpv = nil
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    private func set(_ name: String, _ value: String) {
        if let mpv { mpv_set_property_string(mpv, name, value) }
    }

    private func command(_ args: String...) {
        guard let mpv else { return }
        var c: [UnsafePointer<CChar>?] = args.map { UnsafePointer(strdup($0)) } + [nil]
        defer { c.forEach { free(UnsafeMutablePointer(mutating: $0)) } }
        // Async: the main thread must not wait for a slow stream. mpv copies the arguments.
        mpv_command_async(mpv, 0, &c)
    }

    private enum Event {
        case number(String, Double)
        case flag(String, Bool)
        case tracks([Track])
        case loaded
        case failed(String)
    }

    private func handle(_ e: Event) {
        switch e {
        case .number("time-pos", let v): position = v
        case .number(_, let v): duration = v
        case .flag("pause", let v): paused = v
        case .flag("paused-for-cache", let v): buffering = v
        case .flag(_, let v): ended = v
        case .tracks(let t): tracks = t
        case .loaded: buffering = false
        case .failed(let why): fail(why)
        }
    }

    nonisolated private static func readEvents(_ mpv: OpaquePointer, _ send: (Event) -> Void) {
        while let event = mpv_wait_event(mpv, -1)?.pointee {
            switch event.event_id {
            case MPV_EVENT_SHUTDOWN:
                return
            case MPV_EVENT_PLAYBACK_RESTART:
                send(.loaded)
            case MPV_EVENT_END_FILE:
                let end = event.data.assumingMemoryBound(to: mpv_event_end_file.self).pointee
                if end.reason == MPV_END_FILE_REASON_ERROR { send(.failed(String(cString: mpv_error_string(end.error)))) }
            case MPV_EVENT_PROPERTY_CHANGE:
                let p = event.data.assumingMemoryBound(to: mpv_event_property.self).pointee
                let name = String(cString: p.name)
                guard let data = p.data else { continue }
                if p.format == MPV_FORMAT_DOUBLE {
                    send(.number(name, data.load(as: Double.self)))
                } else if p.format == MPV_FORMAT_FLAG {
                    send(.flag(name, data.load(as: Int32.self) != 0))
                } else if p.format == MPV_FORMAT_STRING, let s = data.load(as: UnsafePointer<CChar>?.self) {
                    send(.tracks((try? JSONDecoder().decode([Track].self, from: Data(String(cString: s).utf8))) ?? []))
                }
            default:
                break
            }
        }
    }
}

/// Works around MoltenVK, as MPVKit's own demo does.
final class VideoLayer: CAMetalLayer {
    /// MoltenVK sets 1x1 to finish a frame, which flickers (mpv-player/mpv#13651).
    override var drawableSize: CGSize {
        get { super.drawableSize }
        set { if newValue.width > 1 && newValue.height > 1 { super.drawableSize = newValue } }
    }

    /// Only takes effect on the main thread; mpv sets it from its own.
    override var wantsExtendedDynamicRangeContent: Bool {
        get { super.wantsExtendedDynamicRangeContent }
        set {
            if Thread.isMainThread {
                super.wantsExtendedDynamicRangeContent = newValue
            } else {
                DispatchQueue.main.sync { super.wantsExtendedDynamicRangeContent = newValue }
            }
        }
    }
}

struct VideoView: UIViewRepresentable {
    let layer: VideoLayer

    final class Host: UIView {
        var video: VideoLayer?
        override func layoutSubviews() {
            super.layoutSubviews()
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            video?.frame = bounds
            CATransaction.commit()
        }
    }

    func makeUIView(context: Context) -> Host {
        let v = Host()
        layer.contentsScale = UIScreen.main.nativeScale
        layer.framebufferOnly = true
        layer.backgroundColor = UIColor.black.cgColor
        v.layer.addSublayer(layer)
        v.video = layer
        return v
    }

    func updateUIView(_ v: Host, context: Context) {}
}
