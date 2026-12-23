import AVKit
import MediaPlayer
import CryptoKit
import PhotosUI
import SwiftUI

/// The full player: cover (or the music video), the scrubber with the hook marked on it, the
/// controls, and the ways into sound, the hook and the queue.
struct NowPlayingView: View {
    @Binding var reelSong: MusicTrack?
    @Environment(\.dismiss) private var dismiss
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @GestureState(resetTransaction: Transaction(animation: .spring(duration: 0.28, bounce: 0.16)))
    private var swipe: PlayerSwipe?
    @State private var dismissalOffset: CGFloat?
    @State private var swipeFeedback = 0
    @GestureState private var scrubFraction: CGFloat?
    @State private var lyricsOpen = false
    @State private var soundOpen = false
    @State private var hookOpen = false
    @State private var queueOpen = false
    @State private var infoOpen = false
    @State private var findingHook = false
    private let testSteps = UserDefaults.standard.string(forKey: "music-test")?.split(separator: ",").map(String.init) ?? []

    var body: some View {
        let p = MusicPlayer.shared
        ZStack {
            (lyricsOpen ? Color(hex: 0x185649) : Theme.bg).ignoresSafeArea()
            if let t = p.current {
                GeometryReader { geo in
                    let compact = geo.size.height < 500
                    HStack(spacing: 28) {
                        if compact && !lyricsOpen { stage(t).frame(maxWidth: geo.size.width * 0.4) }
                        VStack(spacing: compact ? 2 : 12) {
                            HStack {
                                Button { dismiss() } label: {
                                    Image(systemName: "chevron.down").frame(width: 44, height: 44)
                                        .liemoGlass(in: Circle(), interactive: true)
                                }.accessibilityLabel("Close player")
                                VStack(spacing: 3) {
                                    Text(lyricsOpen ? "Lyrics" : "Now Playing").font(.headline)
                                    if !t.album.isEmpty { Text(t.album).font(.caption).lineLimit(1).foregroundStyle(.secondary) }
                                }.frame(maxWidth: .infinity).contentShape(Rectangle()).gesture(playerSwipe)
                                Menu { more(t) } label: {
                                    Image(systemName: "ellipsis").frame(width: 44, height: 44)
                                        .liemoGlass(in: Circle(), interactive: true)
                                }.accessibilityLabel("More options")
                            }
                            if lyricsOpen {
                                songInfo(t)
                                PlaybackLyrics(track: t).id([t.id, t.title, t.artist, String(t.modified), String(t.size)])
                            } else {
                                if !compact {
                                    stage(t).frame(maxHeight: .infinity)
                                }
                                songInfo(t)
                            }
                            scrubber(t).id(t.id)
                            controls
                            #if !targetEnvironment(simulator)
                            if !compact && geo.size.height > 620 {
                                HStack {
                                    Image(systemName: "speaker.fill")
                                    MusicVolume().frame(height: 30)
                                    Image(systemName: "speaker.wave.3.fill")
                                }.font(.footnote).foregroundStyle(.white.opacity(0.65))
                            }
                            #endif
                            tools
                        }
                        .frame(maxWidth: 560)
                    }
                    .padding(.horizontal, compact ? 16 : 22)
                    .padding(.bottom, compact ? 0 : 10)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
                .offset(y: reduceMotion ? 0 : dismissalOffset ?? swipe?.verticalOffset ?? 0)
            } else {
                VStack(spacing: 12) {
                    Text("Nothing playing").font(.system(size: 18, weight: .semibold))
                    Button("Close") { dismiss() }
                }
            }
        }
        .coordinateSpace(name: "nowPlaying")
        .foregroundStyle(Theme.ink)
        .sensoryFeedback(.selection, trigger: swipeFeedback)
        .onAppear {
            if testSteps.contains("lyrics") { lyricsOpen = true }
            if testSteps.contains("sound") { soundOpen = true }
            if testSteps.contains("hook") { hookOpen = true }
            if testSteps.contains("queue") { queueOpen = true }
        }
        .sheet(isPresented: $soundOpen) { SoundSheet().presentationDetents([.medium, .large]).preferredColorScheme(.dark) }
        .sheet(isPresented: $hookOpen) { if let t = p.current { HookEditor(track: t).preferredColorScheme(.dark) } }
        .sheet(isPresented: $queueOpen) { QueueSheet().preferredColorScheme(.dark) }
        .sheet(isPresented: $infoOpen) { if let t = p.current { TrackInfoEditor(track: t).preferredColorScheme(.dark) } }
    }

    private struct PlayerSwipe {
        let horizontal: Bool
        var distance: CGFloat

        var verticalOffset: CGFloat { horizontal ? 0 : max(0, distance) * 0.85 }
        var artworkOffset: CGFloat { horizontal ? (distance * 0.22).clamped(-42, 42) : 0 }
    }

    private var playerSwipe: some Gesture {
        DragGesture(minimumDistance: 14, coordinateSpace: .named("nowPlaying"))
            .updating($swipe) { value, state, transaction in
                transaction.animation = nil
                let horizontal = state?.horizontal ?? (abs(value.translation.width) > abs(value.translation.height))
                state = PlayerSwipe(horizontal: horizontal, distance: horizontal ? value.translation.width : value.translation.height)
            }
            .onEnded { value in
                let horizontal = swipe?.horizontal ?? (abs(value.translation.width) > abs(value.translation.height))
                let distance = horizontal ? value.translation.width : value.translation.height
                let projected = horizontal ? value.predictedEndTranslation.width : value.predictedEndTranslation.height
                let direction: CGFloat = distance < 0 ? -1 : 1
                let threshold: CGFloat = horizontal ? 68 : 96
                let flick = abs(distance) >= 24 && projected * direction >= threshold * 1.5
                guard abs(distance) >= threshold || flick else { return }

                if horizontal {
                    let player = MusicPlayer.shared
                    if distance < 0 { player.next() } else { player.previous(restartIfPlayed: false) }
                    swipeFeedback += 1
                } else if distance > 0 {
                    dismissalOffset = PlayerSwipe(horizontal: false, distance: distance).verticalOffset
                    dismiss()
                }
            }
    }

    private func songInfo(_ t: MusicTrack) -> some View {
        HStack(spacing: 10) {
            if lyricsOpen { Artwork(id: t.id, has: t.hasArt, size: 52) }
            VStack(alignment: .leading, spacing: 2) {
                Text(t.title).font(lyricsOpen ? .headline : .title.bold())
                Text(t.artistName).font(lyricsOpen ? .subheadline : .title3).foregroundStyle(.white.opacity(0.72))
            }
            .lineLimit(1).frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle()).gesture(playerSwipe)
            Button {
                var updated = t
                updated.favorite.toggle()
                MusicLibrary.shared.update(updated)
            } label: {
                Image(systemName: t.favorite ? "heart.fill" : "heart")
                    .font(.body.weight(.medium)).frame(width: 34, height: 34)
                    .liemoGlass(in: Circle(), interactive: true)
            }
            .accessibilityLabel(t.favorite ? "Remove from favorites" : "Add to favorites")

        }
    }

    @ViewBuilder private func stage(_ t: MusicTrack) -> some View {
        if let v = MusicPlayer.shared.video {
            VideoPlayer(player: v)
                .aspectRatio(16 / 9, contentMode: .fit)
                .clipShape(RoundedRectangle(cornerRadius: 12))
        } else {
            GeometryReader { g in
                let side = min(g.size.width, g.size.height)
                Artwork(id: t.id, has: t.hasArt, size: side)
                    .clipShape(RoundedRectangle(cornerRadius: side * 0.1))
                    .overlay {
                        RoundedRectangle(cornerRadius: side * 0.1)
                            .strokeBorder(.white.opacity(0.13))
                    }
                    .id(t.id)
                    .transition(.opacity)
                    .shadow(color: .black.opacity(0.5), radius: 24, y: 10)
                    .scaleEffect(reduceMotion || MusicPlayer.shared.playing ? 1 : 0.96)
                    .animation(reduceMotion ? nil : .spring(duration: 0.35), value: MusicPlayer.shared.playing)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .animation(reduceMotion ? nil : .easeOut(duration: 0.22), value: t.id)
                    .offset(x: reduceMotion ? 0 : swipe?.artworkOffset ?? 0)
            }
            .aspectRatio(1, contentMode: .fit)
            .contentShape(Rectangle())
            .gesture(playerSwipe)
        }
    }

    /// Keep a generous touch target around the thin progress bar.
    private func scrubber(_ t: MusicTrack) -> some View {
        let p = MusicPlayer.shared
        let d = max(t.duration, 0.01)
        let now = scrubFraction.map { $0 * d } ?? p.time
        return VStack(spacing: 0) {
            GeometryReader { g in
                let w = g.size.width
                let progress = min(1, max(0, now / d))
                let diameter: CGFloat = scrubFraction == nil ? 12 : 16
                ZStack(alignment: .leading) {
                    Capsule().fill(.white.opacity(0.25))
                    Capsule().fill(.white).frame(width: w * progress)
                }
                .frame(height: scrubFraction == nil ? 4 : 6)
                .overlay(alignment: .leading) {
                    Circle().fill(.white).frame(width: diameter, height: diameter)
                        .offset(x: (w - diameter) * progress)
                }
                .frame(width: w, height: g.size.height)
                .contentShape(Rectangle())
                .gesture(DragGesture(minimumDistance: 0)
                    .updating($scrubFraction) { v, fraction, _ in
                        guard w > 0 else { return }
                        fraction = (v.location.x / w).clamped(0, 1)
                    }
                    .onEnded { v in
                        guard w > 0, p.current?.id == t.id else { return }
                        p.seekFromPlayer(to: (v.location.x / w).clamped(0, 1) * d, track: t)
                    })
            }
            .frame(height: 44)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("Playback position")
            .accessibilityValue(clock(now))
            .accessibilityAdjustableAction { direction in
                p.seekFromPlayer(to: now + (direction == .increment ? 5 : -5), track: t)
            }
            HStack {
                Text(clock(now)).font(.system(size: 12).monospacedDigit())
                Spacer()
                if p.looping, let h = t.hook { Text("Looping \(clock(h.lowerBound))–\(clock(h.upperBound))").font(.system(size: 11)).foregroundStyle(Color.pink) }
                Spacer()
                Text(clock(d)).font(.system(size: 12).monospacedDigit())
            }
            .foregroundStyle(.white.opacity(0.65))
        }
        .sensoryFeedback(.selection, trigger: scrubFraction != nil) { _, active in active }
    }

    private var controls: some View {
        let p = MusicPlayer.shared
        return HStack(spacing: 0) {
            Button { p.shuffle.toggle() } label: {
                Image(systemName: "shuffle").frame(width: 44, height: 44).liemoGlass(in: Circle(), interactive: true)
                    .foregroundStyle(p.shuffle ? Color(hex: 0xc7f9dc) : .white.opacity(0.7))
            }.accessibilityLabel("Shuffle").accessibilityAddTraits(p.shuffle ? .isSelected : [])
            Spacer()
            Button { p.previous() } label: {
                Image(systemName: "backward.end.fill").frame(width: 48, height: 48).liemoGlass(in: Circle(), interactive: true)
            }.accessibilityLabel("Previous")
            Spacer()
            Button { p.toggle() } label: {
                Image(systemName: p.playing ? "pause.fill" : "play.fill")
                    .font(.title).foregroundStyle(.black).frame(width: 68, height: 68)
                    .liemoGlass(in: Circle(), tint: .white, interactive: true)
            }.accessibilityLabel(p.playing ? "Pause" : "Play")
            Spacer()
            Button { p.next() } label: {
                Image(systemName: "forward.end.fill").frame(width: 48, height: 48).liemoGlass(in: Circle(), interactive: true)
            }.accessibilityLabel("Next")
            Spacer()
            Button {
                p.repeatMode = p.repeatMode == .off ? .all : p.repeatMode == .all ? .one : .off
            } label: {
                Image(systemName: p.repeatMode == .one ? "repeat.1" : "repeat").frame(width: 44, height: 44).liemoGlass(in: Circle(), interactive: true)
                    .foregroundStyle(p.repeatMode == .off ? .white.opacity(0.7) : Color(hex: 0xc7f9dc))
            }.accessibilityLabel("Repeat").accessibilityValue(p.repeatMode.rawValue)
        }.font(.title3)

    }

    private var tools: some View {
        HStack {
            Spacer()
            Button {
                withAnimation(reduceMotion ? nil : .easeInOut(duration: 0.22)) { lyricsOpen.toggle() }
            } label: {
                Image(systemName: lyricsOpen ? "quote.bubble.fill" : "quote.bubble")
                    .frame(width: 44, height: 44).liemoGlass(in: Circle(), interactive: true)
            }.accessibilityLabel("Lyrics").accessibilityAddTraits(lyricsOpen ? .isSelected : [])
            Spacer()
            MusicRoutePicker().frame(width: 44, height: 44).liemoGlass(in: Circle(), interactive: true)
            Spacer()
            Button { queueOpen = true } label: {
                Image(systemName: "list.bullet").frame(width: 44, height: 44).liemoGlass(in: Circle(), interactive: true)
            }.accessibilityLabel("Queue")
            Spacer()
        }
        .font(.title2).foregroundStyle(.white.opacity(0.85))
    }

    @ViewBuilder private func more(_ t: MusicTrack) -> some View {
        let p = MusicPlayer.shared
        Section {
            Button { soundOpen = true } label: {
                Label(p.sound.isNormal ? "Sound" : soundLabel(p.sound), systemImage: "slider.horizontal.3")
            }
            Button {
                findingHook = true
                Task { await p.setLooping(!p.looping); findingHook = false }
            } label: {
                Label(findingHook ? "Finding…" : p.looping ? "Stop Loop" : "Loop Hook", systemImage: "repeat.circle")
            }.disabled(findingHook)
            Button { hookOpen = true } label: { Label("Edit Hook", systemImage: "scissors") }
        }
        Section {
            Toggle("Shuffle", systemImage: "shuffle", isOn: Binding(get: { p.shuffle }, set: { p.shuffle = $0 }))
            Picker("Repeat", selection: Binding(get: { p.repeatMode }, set: { p.repeatMode = $0 })) {
                Text("Off").tag(RepeatMode.off)
                Text("All").tag(RepeatMode.all)
                Text("One").tag(RepeatMode.one)
            }
        }
        Menu {
            Button("15 minutes") { p.sleep(after: 15) }
            Button("30 minutes") { p.sleep(after: 30) }
            Button("45 minutes") { p.sleep(after: 45) }
            Button("1 hour") { p.sleep(after: 60) }
            Button("When this song ends") { p.sleepAfterThisSong() }
            if p.sleepAt != nil || p.stopAfterTrack { Button("Turn off", role: .destructive) { p.sleep(after: nil) } }
        } label: {
            Label(p.sleepAt.map { "Sleep at \($0.formatted(date: .omitted, time: .shortened))" } ?? (p.stopAfterTrack ? "Sleep after this song" : "Sleep timer"), systemImage: "moon.zzz")
        }
        if !t.isVideo {
            Button { dismiss(); DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { reelSong = t } } label: {
                Label("Make a reel with it", systemImage: "wand.and.stars")
            }
        }
        Button { infoOpen = true } label: { Label("Edit info", systemImage: "pencil") }
        ShareLink(item: t.url) { Label("Share", systemImage: "square.and.arrow.up") }
    }

    private func soundLabel(_ s: SoundSettings) -> String {
        var parts: [String] = []
        if s.speed != 1 { parts.append(String(format: "%.2f×", s.speed)) }
        if s.pitch != 0 { parts.append(String(format: "%+.0f st", s.pitch)) }
        if s.reverb > 0 { parts.append("reverb") }
        if s.bass != 0 || s.treble != 0 { parts.append("EQ") }
        return parts.joined(separator: " · ")
    }
}

private extension MusicPlayer {
    func seekFromPlayer(to seconds: Double, track: MusicTrack) {
        guard current?.id == track.id else { return }
        if looping, current?.hook?.contains(seconds) != true {
            Task {
                guard current?.id == track.id else { return }
                await setLooping(false)
                if current?.id == track.id { seek(to: seconds) }
            }
        } else {
            seek(to: seconds)
        }
    }
}

private struct MusicVolume: UIViewRepresentable {
    func makeUIView(context: Context) -> MPVolumeView {
        let view = MPVolumeView()
        view.tintColor = .white.withAlphaComponent(0.8)
        return view
    }
    func updateUIView(_ uiView: MPVolumeView, context: Context) {}
}

private struct MusicRoutePicker: UIViewRepresentable {
    func makeUIView(context: Context) -> AVRoutePickerView {
        let view = AVRoutePickerView()
        view.tintColor = .white
        view.activeTintColor = .systemPink
        return view
    }
    func updateUIView(_ uiView: AVRoutePickerView, context: Context) {}
}

private struct PlaybackLyrics: View {
    let track: MusicTrack
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var loaded = false
    @State private var browsing = false
    @State private var lookupAttempt = 0
    @State private var plain = ""
    @State private var lines: [LyricLine] = []

    var body: some View {
        Group {
            if !loaded {
                ProgressView("Finding lyrics…")
            } else if !lines.isEmpty {
                syncedLyrics
            } else if !plain.isEmpty {
                ScrollView {
                    Label("Unsynced lyrics", systemImage: "text.alignleft")
                        .font(.caption.bold()).foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    Text(plain)
                        .font(.title2.bold()).lineSpacing(9)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .padding(18)
            } else {
                VStack(spacing: 16) {
                    Image(systemName: "quote.bubble").font(.largeTitle).accessibilityHidden(true)
                    Text("No lyrics available")
                        .font(.footnote.weight(.medium))
                        .foregroundStyle(.white.opacity(0.75))
                    Button("Try again") { lookupAttempt += 1 }
                        .musicButton()
                        .font(.footnote.weight(.semibold))
                }
                .padding(.horizontal, 22)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .task(id: lookupAttempt) { await loadLyrics() }
    }

    static func cacheURL(_ track: MusicTrack) -> URL {
        let metadata = SHA256.hash(data: Data((track.artist + "\u{0}" + track.title).utf8))
            .map { String(format: "%02x", $0) }.joined()
        return URL.cachesDirectory.appendingPathComponent("PlaybackLyrics", isDirectory: true)
            .appendingPathComponent("\(track.id)-\(track.size)-\(track.modified)-\(metadata).json")
    }

    static func resolve(_ track: MusicTrack, retry: Bool = false) async -> SongMatcher.Fetched {
        let sidecar = track.url.deletingPathExtension().appendingPathExtension("lrc")
        if let text = try? String(contentsOf: sidecar, encoding: .utf8),
           !SongLibrary.parseLRC(text).isEmpty { return .init(synced: text, plain: nil) }

        let cache = cacheURL(track)
        let cached = (try? Data(contentsOf: cache)).flatMap { try? JSONDecoder().decode(SongMatcher.Fetched.self, from: $0) }
        if let cached, !cached.syncedLines.isEmpty { return cached }
        let embedded = try? await AVURLAsset(url: track.url).load(.lyrics)
        if let embedded, !SongLibrary.parseLRC(embedded).isEmpty { return .init(synced: embedded, plain: nil) }
        let local = embedded?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let fallback = SongMatcher.Fetched(synced: nil, plain: local.isEmpty ? cached?.plain : local)
        if !retry, cached != nil { return fallback }
        guard !Task.isCancelled else { return fallback }
        let (_, result) = await SongMatcher.identify(
            url: track.url, fallbackName: track.title, fallbackArtist: track.artist,
            duration: track.duration > 0 ? track.duration : nil
        )
        guard !Task.isCancelled, result.anyText != nil else { return fallback }
        if let data = try? JSONEncoder().encode(result) {
            try? FileManager.default.createDirectory(at: cache.deletingLastPathComponent(), withIntermediateDirectories: true)
            try? data.write(to: cache, options: .atomic)
        }
        return result.syncedLines.isEmpty && fallback.anyText != nil ? fallback : result
    }

    private func loadLyrics() async {
        loaded = false
        let result = await Self.resolve(track, retry: lookupAttempt > 0)
        guard !Task.isCancelled else { return }
        lines = result.syncedLines
        plain = result.plain?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        loaded = true
    }

    private var syncedLyrics: some View {
        let player = MusicPlayer.shared
        let active = lines.lastIndex { $0.time <= player.time }
        return ScrollViewReader { scroll in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(lines.indices, id: \.self) { index in
                        let line = lines[index]
                        Button {
                            browsing = false
                            player.seekFromPlayer(to: line.time, track: track)
                        } label: {
                            Text(line.text)
                                .font(.title.weight(.heavy))
                                .lineSpacing(3)
                                .foregroundStyle(.white.opacity(active == index ? 1 : index < (active ?? 0) ? 0.7 : 0.54))
                                .multilineTextAlignment(.leading)
                                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                                .padding(.vertical, 7).contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityAddTraits(active == index ? .isSelected : [])
                        .accessibilityHint("Seek to " + clock(line.time))
                        .id(index)
                    }
                }
                .padding(.top, 16).padding(.bottom, 80)
            }
            .scrollIndicators(.hidden)
            .simultaneousGesture(DragGesture(minimumDistance: 12).onChanged { _ in browsing = true })
            .overlay(alignment: .bottomTrailing) {
                if browsing {
                    Button("Follow lyrics", systemImage: "scope") { browsing = false }
                        .font(.footnote.bold()).musicButton(prominent: true).padding(12)
                }
            }
            .onChange(of: browsing ? nil : (active ?? 0), initial: true) { _, index in
                guard let index else { return }
                withAnimation(reduceMotion ? nil : .easeInOut(duration: 0.25)) {
                    scroll.scrollTo(index, anchor: UnitPoint(x: 0.5, y: 0.32))
                }
            }
        }
    }

}

// MARK: - Sound

struct SoundSheet: View {
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let p = MusicPlayer.shared
        let s = Binding(get: { p.sound }, set: { p.sound = $0 })
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 8) {
                            ForEach(SoundSettings.presets) { pr in
                                Button { p.sound = pr.sound } label: {
                                    Text(pr.name).font(.system(size: 13, weight: .medium))
                                        .padding(.vertical, 4)
                                }.musicButton(prominent: p.sound == pr.sound)
                            }
                        }
                    }
                    slider("Speed", value: s.speed, range: 0.5...2, step: 0.01, text: String(format: "%.2f×", p.sound.speed))
                    Toggle("Pitch follows speed (like a record)", isOn: s.vinyl).font(.system(size: 14))
                    slider("Pitch", value: s.pitch, range: -12...12, step: 1, text: p.sound.pitch == 0 ? "Original" : String(format: "%+.0f semitones", p.sound.pitch))
                    if p.video != nil {
                        Text("Music videos change speed only; pitch, reverb and EQ work on songs.")
                            .font(.system(size: 12)).foregroundStyle(Theme.muted)
                    }
                    slider("Reverb", value: s.reverb, range: 0...1, step: 0.01, text: p.sound.reverb == 0 ? "Off" : "\(Int(p.sound.reverb * 100))%")
                    slider("Room", value: s.room, range: 0...1, step: 0.01, text: p.sound.room < 0.25 ? "Room" : p.sound.room < 0.5 ? "Big room" : p.sound.room < 0.75 ? "Hall" : "Cathedral")
                    slider("Bass", value: s.bass, range: -12...12, step: 0.5, text: String(format: "%+.1f dB", p.sound.bass))
                    slider("Treble", value: s.treble, range: -12...12, step: 0.5, text: String(format: "%+.1f dB", p.sound.treble))
                }
                .padding(16)
            }
            .background(Theme.bg)
            .navigationTitle("Sound")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Reset") { p.sound = SoundSettings() } }
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
            }
        }
    }

    private func slider(_ name: String, value: Binding<Double>, range: ClosedRange<Double>, step: Double, text: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(name).font(.system(size: 14, weight: .medium))
                Spacer()
                Text(text).font(.system(size: 13).monospacedDigit()).foregroundStyle(Theme.muted)
            }
            Slider(value: value, in: range, step: step).tint(.white)
        }
    }
}

// MARK: - The hook

/// Pick the part of the song that hits: drag its edges on the waveform, hear it looped, or let
/// Liemo find it again.
struct HookEditor: View {
    let track: MusicTrack
    @Environment(\.dismiss) private var dismiss
    @State private var peaks: [Float] = []
    @State private var start = 0.0
    @State private var end = 0.0
    @State private var bpm = 0.0
    @State private var found: ClosedRange<Double>?
    @State private var loading = true
    @State private var dragStart: (Double, Double)?

    var body: some View {
        let d = max(track.duration, 0.01)
        NavigationStack {
            VStack(alignment: .leading, spacing: 18) {
                Text(track.title).font(.system(size: 17, weight: .semibold)).lineLimit(1)
                Text("The hook is the part that hits. Drag its edges, or drag the middle to move it.")
                    .font(.system(size: 13)).foregroundStyle(Theme.muted)
                GeometryReader { g in
                    let w = g.size.width
                    let x0 = w * start / d, x1 = w * end / d
                    ZStack(alignment: .leading) {
                        HStack(alignment: .center, spacing: 1) {
                            ForEach(Array(peaks.enumerated()), id: \.offset) { i, v in
                                let t = Double(i) / Double(max(1, peaks.count)) * d
                                Capsule().fill(t >= start && t <= end ? Color.pink : Theme.ink.opacity(0.3))
                                    .frame(maxWidth: .infinity).frame(height: max(2, CGFloat(v) * g.size.height))
                            }
                        }
                        .frame(maxHeight: .infinity)
                        if loading { ProgressView().frame(maxWidth: .infinity) }
                        // The band and its handles.
                        Rectangle().fill(Color.pink.opacity(0.12)).frame(width: max(2, x1 - x0)).offset(x: x0)
                            .gesture(DragGesture().onChanged { v in
                                let base = dragStart ?? (start, end)
                                dragStart = base
                                let len = base.1 - base.0
                                let s = min(max(0, base.0 + v.translation.width / w * d), d - len)
                                start = s; end = s + len
                            }.onEnded { _ in dragStart = nil; preview() })
                        handle(at: x0) { x in start = min(max(0, x / w * d), end - 1) }
                        handle(at: x1) { x in end = max(min(d, x / w * d), start + 1) }
                    }
                    .coordinateSpace(name: "hook")
                }
                .frame(height: 120)
                HStack {
                    Text("\(clock(start)) – \(clock(end))").font(.system(size: 15, weight: .semibold).monospacedDigit())
                    Text(String(format: "%.1f s", end - start)).font(.system(size: 13)).foregroundStyle(Theme.muted)
                    Spacer()
                    if bpm > 0 { Text("\(Int(bpm.rounded())) BPM").font(.system(size: 13)).foregroundStyle(Theme.muted) }
                }
                HStack(spacing: 10) {
                    Button { preview() } label: { Label("Hear it looped", systemImage: "repeat").frame(maxWidth: .infinity) }
                        .musicButton()
                    Button {
                        if let f = found { start = f.lowerBound; end = f.upperBound; preview() }
                    } label: { Label("Find it for me", systemImage: "sparkles").frame(maxWidth: .infinity) }
                        .musicButton().disabled(found == nil)
                }
                if bpm > 0 {
                    HStack(spacing: 8) {
                        Text("Length").font(.system(size: 13)).foregroundStyle(Theme.muted)
                        ForEach([4, 8, 16, 32], id: \.self) { beats in
                            Button("\(beats / 4) bar\(beats == 4 ? "" : "s")") {
                                end = min(d, start + 60 / bpm * Double(beats))
                                preview()
                            }
                            .font(.system(size: 13)).musicButton()
                        }
                    }
                }
                Spacer()
            }
            .padding(16)
            .background(Theme.bg)
            .navigationTitle("The hook")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") { save(); dismiss() }.disabled(loading || end - start < 1)
                }
            }
        }
        .task {
            let a = await HookFinder.analyze(track.url)
            loading = false
            guard let a else { return }
            peaks = a.peaks
            bpm = a.bpm
            found = a.hook
            start = track.hookStart ?? a.hook.lowerBound
            end = track.hookEnd ?? a.hook.upperBound
        }
    }

    private func handle(at x: CGFloat, move: @escaping (CGFloat) -> Void) -> some View {
        Capsule().fill(Color.white).frame(width: 6, height: 120)
            .overlay(Capsule().stroke(Color.pink, lineWidth: 2))
            .frame(width: 30)
            .contentShape(Rectangle())
            .offset(x: x - 15)
            .gesture(DragGesture(coordinateSpace: .named("hook")).onChanged { v in move(v.location.x) }.onEnded { _ in preview() })
    }

    private func save() {
        guard var t = MusicLibrary.shared.track(track.id) else { return }
        t.hookStart = start
        t.hookEnd = end
        MusicLibrary.shared.update(t)
        if MusicPlayer.shared.current?.id == t.id { MusicPlayer.shared.hookChanged() }
    }

    /// Save it and loop it, so what you hear is what you picked.
    private func preview() {
        save()
        let p = MusicPlayer.shared
        if p.current?.id != track.id { p.play([track.id]) }
        Task { if !p.looping { await p.setLooping(true) } else { p.hookChanged() } }
    }
}

// MARK: - Queue

struct QueueSheet: View {
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        let p = MusicPlayer.shared
        let lib = MusicLibrary.shared
        NavigationStack {
            List {
                Section("Now playing") {
                    if let t = p.current { row(t, current: true) }
                }
                Section("Up next") {
                    ForEach(Array(p.queue.enumerated()), id: \.offset) { i, id in
                        if i > p.index, let t = lib.track(id) {
                            Button { p.jump(to: i) } label: { row(t, current: false) }.buttonStyle(.plain)
                        }
                    }
                    .onMove { p.moveInQueue(from: $0, to: $1) }
                    .onDelete { p.removeFromQueue(at: $0) }
                }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.bg)
            .navigationTitle("Queue")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Clear") { p.clearUpNext() } }
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
                ToolbarItem(placement: .primaryAction) { EditButton() }
            }
        }
    }

    private func row(_ t: MusicTrack, current: Bool) -> some View {
        HStack(spacing: 12) {
            Artwork(id: t.id, has: t.hasArt, size: 40, video: t.isVideo)
            VStack(alignment: .leading, spacing: 2) {
                Text(t.title).font(.system(size: 14, weight: .medium)).foregroundStyle(current ? Color.pink : Theme.ink).lineLimit(1)
                Text(t.artistName).font(.system(size: 12)).foregroundStyle(Theme.muted).lineLimit(1)
            }
            Spacer()
        }
        .listRowBackground(Theme.surface1)
    }
}

// MARK: - Info

struct TrackInfoEditor: View {
    let track: MusicTrack
    @Environment(\.dismiss) private var dismiss
    @State private var t: MusicTrack
    @State private var cover: PhotosPickerItem?

    init(track: MusicTrack) {
        self.track = track
        _t = State(initialValue: track)
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    HStack {
                        Spacer()
                        PhotosPicker(selection: $cover, matching: .images) {
                            VStack(spacing: 6) {
                                Artwork(id: t.id, has: t.hasArt, size: 120, video: t.isVideo)
                                Text("Change cover").font(.system(size: 13))
                            }
                        }
                        Spacer()
                    }
                    .listRowBackground(Color.clear)
                }
                Section {
                    TextField("Title", text: $t.title)
                    TextField("Artist", text: $t.artist)
                    TextField("Album", text: $t.album)
                    TextField("Album artist", text: $t.albumArtist)
                    TextField("Genre", text: $t.genre)
                    TextField("Year", value: $t.year, format: .number.grouping(.never)).keyboardType(.numberPad)
                    TextField("Track number", value: $t.trackNumber, format: .number).keyboardType(.numberPad)
                }
                Section {
                    LabeledContent("File", value: t.file)
                    LabeledContent("Length", value: clock(t.duration))
                    LabeledContent("Played", value: "\(t.plays) time\(t.plays == 1 ? "" : "s")")
                }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.bg)
            .navigationTitle("Info")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") {
                        // Keep what changed elsewhere meanwhile (plays, hook); take the edited fields.
                        guard var cur = MusicLibrary.shared.track(t.id) else { dismiss(); return }
                        cur.title = t.title.isEmpty ? cur.title : t.title
                        cur.artist = t.artist
                        cur.album = t.album
                        cur.albumArtist = t.albumArtist
                        cur.genre = t.genre
                        cur.year = t.year
                        cur.trackNumber = t.trackNumber
                        MusicLibrary.shared.update(cur)
                        dismiss()
                    }
                }
            }
        }
        .onChange(of: cover) { _, item in
            guard let item else { return }
            Task {
                if let data = try? await item.loadTransferable(type: Data.self), let img = UIImage(data: data) {
                    MusicLibrary.shared.setCover(track, image: img)
                    t.hasArt = true
                }
            }
        }
    }
}

// MARK: - Settings

struct MusicSettingsView: View {
    @Environment(\.dismiss) private var dismiss
    @AppStorage("music-per-song-sound") private var perSong = false
    @AppStorage("music-start-at-hook") private var startAtHook = false
    @State private var rescanning = false
    @State private var fetching = false
    @State private var completed = 0
    @State private var timed = 0
    @State private var untimed = 0
    @State private var total = 0

    var body: some View {
        let lib = MusicLibrary.shared
        let p = MusicPlayer.shared
        NavigationStack {
            Form {
                Section {
                    Toggle("Remember each song's sound", isOn: $perSong)
                    Toggle("Start songs at their hook", isOn: $startAtHook)
                    Picker("Repeat", selection: Binding(get: { p.repeatMode }, set: { p.repeatMode = $0 })) {
                        Text("Off").tag(RepeatMode.off)
                        Text("All").tag(RepeatMode.all)
                        Text("This song").tag(RepeatMode.one)
                    }
                    Toggle("Shuffle", isOn: Binding(get: { p.shuffle }, set: { p.shuffle = $0 }))
                } header: { Text("Playing") } footer: {
                    Text("With “Remember each song's sound” on, speed, pitch, reverb and EQ stick to the song you set them on. Off, they apply to everything.")
                }
                Section {
                    Button(fetching ? "Stop lookup" : "Find lyrics for all songs") {
                        fetching.toggle()
                    }
                    .disabled(!fetching && lib.songs.isEmpty)
                    if total > 0 {
                        ProgressView(value: Double(completed), total: Double(total))
                        Text("\(completed)/\(total) checked · \(timed) synced · \(untimed) plain · \(completed - timed - untimed) missing")
                            .font(.footnote)
                    }
                } header: { Text("Lyrics") } footer: {
                    Text("Checks local lyrics first, then uses Shazam and LRCLIB for missing timings. Keep settings open during lookup. Synced results are cached on this device.")
                }
                Section {
                    LabeledContent("Songs", value: "\(lib.songs.count)")
                    LabeledContent("Music videos", value: "\(lib.videos.count)")
                    LabeledContent("Playlists", value: "\(lib.playlists.count)")
                    Button {
                        rescanning = true
                        Task { await lib.scan(); rescanning = false }
                    } label: { HStack { Text("Look for new files"); if rescanning { Spacer(); ProgressView() } } }
                } header: { Text("Library") } footer: {
                    Text("Liemo's music lives in Files › On My iPhone › Liemo › Music. Drop songs or folders there (from Files, AirDrop or a computer) and they show up here.")
                }
                Section {
                    Button("Reset sound to normal") { p.sound = SoundSettings() }
                    Button("Forget play counts") {
                        for var t in lib.tracks where t.plays > 0 { t.plays = 0; t.lastPlayed = nil; lib.update(t) }
                    }
                    Button("Forget every hook") {
                        for var t in lib.tracks where t.hookStart != nil { t.hookStart = nil; t.hookEnd = nil; lib.update(t) }
                    }
                }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.bg)
            .task(id: fetching) {
                guard fetching else { return }
                let songs = lib.songs
                total = songs.count
                completed = 0
                timed = 0
                untimed = 0
                for song in songs {
                    guard !Task.isCancelled else { return }
                    let result = await PlaybackLyrics.resolve(song, retry: true)
                    guard !Task.isCancelled else { return }
                    if !result.syncedLines.isEmpty { timed += 1 }
                    else if result.anyText != nil { untimed += 1 }
                    completed += 1
                }
                fetching = false
            }
            .navigationTitle("Music settings")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
    }
}
