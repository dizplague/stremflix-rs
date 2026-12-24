import SwiftUI

struct PlayerScreen: View {
    @EnvironmentObject private var store: Store
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var phase
    let playback: Playback
    @StateObject private var player = MPVPlayer()
    @State private var controls = true
    /// Where the slider is being dragged to.
    @State private var dragged: Double?
    @State private var closed = false

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            VideoView(layer: player.layer).ignoresSafeArea()
            Color.clear.contentShape(Rectangle()).ignoresSafeArea()
                .onTapGesture { withAnimation { controls.toggle() } }
                .accessibilityLabel("Show or hide the controls")
            if let error = player.error {
                Message(icon: "exclamationmark.triangle", title: "This stream can't be played", text: error).allowsHitTesting(false)
            } else if player.buffering {
                ProgressView().controlSize(.large).allowsHitTesting(false)
            }
            if controls || player.error != nil { overlay }
        }
        .statusBarHidden(!controls)
        .persistentSystemOverlays(controls ? .automatic : .hidden)
        .task { await open() }
        // Hides the controls 4 s after the last change of what is listed.
        .task(id: "\(controls)\(player.paused)\(player.buffering)\(dragged != nil)") {
            guard controls, !player.paused, !player.buffering, dragged == nil else { return }
            try? await Task.sleep(nanoseconds: 4_000_000_000)
            if !Task.isCancelled { withAnimation { controls = false } }
        }
        .task { await saveRegularly() }
        .onChange(of: phase) { p in
            if p == .background { player.enterBackground(); save() } else if p == .active { player.enterForeground() }
        }
        .onAppear { UIApplication.shared.isIdleTimerDisabled = true }
        .onDisappear { UIApplication.shared.isIdleTimerDisabled = false }
    }

    private var overlay: some View {
        VStack {
            HStack(spacing: 20) {
                Button(action: close) { Image(systemName: "xmark").font(.title3.bold()).frame(width: 44, height: 44) }
                    .accessibilityLabel("Close")
                Text(playback.title).font(.headline).lineLimit(1)
                Spacer()
                trackMenu
            }
            Spacer()
            if player.error == nil {
                HStack(spacing: 48) {
                    Button { player.skip(-10) } label: { Image(systemName: "gobackward.10").font(.title) }.accessibilityLabel("Back 10 seconds")
                    Button { player.ended ? player.seek(to: 0) : player.togglePause() } label: {
                        Image(systemName: player.paused || player.ended ? "play.fill" : "pause.fill").font(.system(size: 44)).frame(width: 60, height: 60)
                    }
                    .accessibilityLabel(player.paused || player.ended ? "Play" : "Pause")
                    Button { player.skip(10) } label: { Image(systemName: "goforward.10").font(.title) }.accessibilityLabel("Forward 10 seconds")
                }
                Spacer()
                HStack(spacing: 12) {
                    Text(clock(dragged ?? player.position)).accessibilityIdentifier("position")
                    Slider(value: .init(get: { min(dragged ?? player.position, max(player.duration, 1)) }, set: { dragged = $0 }), in: 0...max(player.duration, 1)) { editing in
                        if !editing, let to = dragged { player.seek(to: to); dragged = nil }
                    }
                    .disabled(player.duration <= 0)
                    Text(clock(player.duration)).accessibilityIdentifier("duration")
                }
                .font(.footnote.monospacedDigit())
            }
        }
        .padding()
        .foregroundStyle(.white)
        .tint(.white)
        .background(LinearGradient(colors: [.black.opacity(0.7), .clear, .black.opacity(0.7)], startPoint: .top, endPoint: .bottom).ignoresSafeArea().allowsHitTesting(false))
    }

    @ViewBuilder private var trackMenu: some View {
        let audio = player.tracks.filter { $0.type == "audio" }, subs = player.tracks.filter { $0.type == "sub" }
        if audio.count > 1 || !subs.isEmpty {
            Menu {
                if audio.count > 1 { trackPicker("Audio", "audio", audio, off: false) }
                if !subs.isEmpty { trackPicker("Subtitles", "sub", subs, off: true) }
            } label: {
                Image(systemName: "captions.bubble").font(.title3).frame(width: 44, height: 44)
            }
            .accessibilityLabel("Audio and subtitles")
        }
    }

    private func trackPicker(_ name: String, _ type: String, _ tracks: [Track], off: Bool) -> some View {
        Picker(name, selection: .init(get: { tracks.first(where: \.selected)?.trackID }, set: { player.select(type, $0) })) {
            if off { Text("Off").tag(Int?.none) }
            ForEach(tracks) { Text($0.label).tag(Int?.some($0.trackID)) }
        }
        .pickerStyle(.menu)
    }

    private func open() async {
        guard let engine = store.engine else { return }
        struct Playable: Decodable { let url: String }
        do {
            let p: Playable = try await engine.call("play", ["source": playback.source])
            // Closed while the torrent was looking for peers.
            guard !closed else { try? await engine.run("stop"); return }
            player.open(url: p.url, headers: playback.headers, start: playback.start)
        } catch {
            player.fail(error.localizedDescription)
        }
    }

    private func save() {
        let (position, duration) = (player.position, player.duration)
        Task { await store.save(playback, position: position, duration: duration) }
    }

    private func saveRegularly() async {
        while !Task.isCancelled {
            try? await Task.sleep(nanoseconds: 5_000_000_000)
            if !Task.isCancelled, !closed, !player.paused, player.position > 0 { await store.save(playback, position: player.position, duration: player.duration) }
        }
    }

    private func close() {
        guard !closed else { return }
        closed = true
        let (position, duration) = (player.position, player.duration)
        player.close()
        Task {
            // Before dismissing: Home reloads Continue Watching then.
            await store.save(playback, position: position, duration: duration)
            if let engine = store.engine { Task { try? await engine.run("stop") } }
            dismiss()
        }
    }

    private func clock(_ seconds: Double) -> String {
        let s = Int(max(seconds, 0))
        return s >= 3600 ? String(format: "%d:%02d:%02d", s / 3600, s / 60 % 60, s % 60) : String(format: "%d:%02d", s / 60, s % 60)
    }
}
