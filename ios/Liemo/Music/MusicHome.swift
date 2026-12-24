import AVKit
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// Which half of Liemo is on screen: the video editor or the music player.
enum AppMode: String { case editor, music }

/// Liemo's music player: your songs and music videos by song, artist, album, genre and
/// playlist, with a player that can speed songs up, slow them down, shift their pitch, add
/// reverb and loop the part that hits.
struct MusicHome: View {
    @AppStorage("liemo-mode") private var mode = AppMode.editor.rawValue
    private enum Page: String {
        case home = "Home", library = "Library", favorites = "Favorites", search = "Search"
        var icon: String {
            switch self {
            case .home: "house.fill"
            case .library: "square.grid.2x2.fill"
            case .favorites: "heart.fill"
            case .search: "magnifyingglass"
            }
        }
    }
    private enum Feed: String, CaseIterable {
        case all = "All", new = "Recently Added", popular = "Hot Tracks", liked = "Liked Songs"
    }
    private enum Shelf: String, CaseIterable {
        case all = "All", liked = "Liked Songs", playlists = "Playlists", albums = "Albums", artists = "Artists", videos = "Videos", genres = "Genres"
    }
    @State private var feed: Feed = .all
    @State private var shelf: Shelf = .all
    @State private var page: Page = UserDefaults.standard.string(forKey: "music-test") == "shelf" ? .library : .home
    @State private var search = ""
    @FocusState private var searching: Bool
    @State private var importing = false
    @State private var importingFolder = false
    @State private var settings = false
    @State private var nowPlaying = false
    @State private var reelSong: MusicTrack?
    @State private var path = NavigationPath()
    private var library: MusicLibrary { .shared }
    private var player: MusicPlayer { .shared }

    var body: some View {
        // Reserve the controls' actual height so rows cannot scroll underneath them.
        VStack(spacing: 0) {
            browsingStack.clipped()
            VStack(spacing: 10) {
                if player.current != nil { MiniPlayer { nowPlaying = true } }
                if !searching {
                    HStack(spacing: 10) {
                        HStack(spacing: 0) {
                            ForEach([Page.home, .library, .favorites], id: \.self) { dockItem($0) }
                            Button { settings = true } label: {
                                Image(systemName: "person.crop.circle").font(.title3)
                                    .frame(minWidth: 42, maxWidth: .infinity, minHeight: 46)
                            }.accessibilityLabel("Music Settings")
                        }.padding(4).liemoGlass(in: Capsule())
                        dockItem(.search).padding(4).liemoGlass(in: Circle(), interactive: true)
                    }
                }
            }
            .padding(.horizontal, 16).padding(.bottom, 6)
        }
        .background(Theme.bg.ignoresSafeArea())
        .tint(.white)
        .task {
            await library.scan()
            // For checks: `-music-test <steps>` (comma-separated: play, video, open, loop, sound,
            // hook, queue, lyrics) drives the player silently.
            if let steps = UserDefaults.standard.string(forKey: "music-test")?.split(separator: ","), !library.tracks.isEmpty {
                player.silent = true
                if steps.contains("video") { player.play(library.videos.map(\.id)) }
                if steps.contains("play") { player.play(SongSort.title.apply(library.songs).map(\.id), at: 1) }
                if steps.contains("loop") { await player.setLooping(true) }
                if steps.contains("sound") { player.sound = SoundSettings.presets[3].sound }
                if steps.contains("open") { nowPlaying = true }
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: UIApplication.willEnterForegroundNotification)) { _ in
            // Files dropped into the Music folder from the Files app or a computer show up.
            Task { await library.scan() }
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.audio, .movie, .mpeg4Movie, .quickTimeMovie], allowsMultipleSelection: true) { r in
            if case .success(let urls) = r { Task { await library.importItems(urls) } }
        }
        .fileImporter(isPresented: $importingFolder, allowedContentTypes: [.folder], allowsMultipleSelection: true) { r in
            if case .success(let urls) = r { Task { await library.importItems(urls) } }
        }
        .sheet(isPresented: $settings) { MusicSettingsView().preferredColorScheme(.dark) }
        .fullScreenCover(isPresented: $nowPlaying) { NowPlayingView(reelSong: $reelSong).preferredColorScheme(.dark) }
        .fullScreenCover(item: $reelSong) { t in
            QuickReelView(done: { id in
                reelSong = nil
                if let id {
                    // Over to the editor, straight into the new reel.
                    player.pause()
                    UserDefaults.standard.set(id, forKey: "liemo-open-project")
                    mode = AppMode.editor.rawValue
                }
            }, song: t.url)
            .preferredColorScheme(.dark)
        }
        .alert("Music", isPresented: Binding(get: { player.error != nil }, set: { if !$0 { player.error = nil } })) {
            Button("OK") { player.error = nil }
        } message: { Text(player.error ?? "") }
    }

    private var browsingStack: some View {
        NavigationStack(path: $path) {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    header
                    if let status = library.status {
                        HStack { ProgressView(); Text(status).font(.footnote) }
                    }
                    switch page {
                    case .home:
                        if library.tracks.isEmpty {
                            if library.status == nil { empty }
                        } else { highlights }
                    case .library:
                        chips(Shelf.allCases, selection: $shelf)
                        switch shelf {
                        case .all:
                            if library.tracks.isEmpty { empty }
                            else { TrackList(tracks: SongSort.title.apply(library.tracks), reelSong: $reelSong) }
                        case .liked: favorites
                        case .playlists: content(.playlists)
                        case .artists: content(.artists)
                        case .albums: content(.albums)
                        case .genres: content(.genres)
                        case .videos: content(.videos)
                        }
                    case .favorites:
                        favorites
                    case .search:
                        HStack {
                            Image(systemName: "magnifyingglass")
                            TextField("Songs, artists, albums", text: $search)
                                .focused($searching).autocorrectionDisabled().submitLabel(.search).onSubmit { searching = false }.onAppear { searching = true }
                            if !search.isEmpty { Button { search = "" } label: { Image(systemName: "xmark.circle.fill") } }
                            if searching { Button("Done") { searching = false } }
                        }.padding(14).liemoGlass(in: Capsule())
                        if search.isEmpty { categories }
                        else { SearchResults(query: search, reelSong: $reelSong) }
                    }
                }
                .padding(.horizontal, 20).padding(.bottom, 12)
            }
            .id(page)
            .background(Theme.bg.ignoresSafeArea())
            .toolbar(.hidden, for: .navigationBar)
            .scrollDismissesKeyboard(.immediately)
            .refreshable { await library.scan() }
            .navigationDestination(for: MusicTab.self) { tab in
                ScrollView {
                    content(tab).padding(.horizontal, 20).padding(.bottom, 12)
                }
                .background(Theme.bg.ignoresSafeArea())
                .navigationTitle(tab.title)
            }
            .navigationDestination(for: MusicRoute.self) { r in
                MusicListPage(route: r, reelSong: $reelSong)
            }
        }
    }

    private func dockItem(_ item: Page) -> some View {
        let selected = item == page
        return Button {
            path = NavigationPath()
            page = item
            searching = item == .search
        } label: {
            HStack(spacing: 6) {
                Image(systemName: item.icon).font(.body)
                if selected && item != .search { Text(item.rawValue).font(.footnote.bold()).lineLimit(1).minimumScaleFactor(0.75) }
            }
            .padding(.horizontal, selected && item != .search ? 9 : 0)
            .frame(minWidth: selected && item != .search ? 94 : 42, maxWidth: item == .search ? 46 : .infinity, minHeight: 46)
            .background(selected ? Color.white.opacity(0.18) : .clear, in: Capsule())
            .overlay { if selected { Capsule().strokeBorder(.white.opacity(0.25)) } }
            .foregroundStyle(.white)
        }.accessibilityLabel(item.rawValue).accessibilityAddTraits(selected ? .isSelected : [])
    }

    @ViewBuilder private var favorites: some View {
        let liked = library.tracks.filter(\.favorite)
        if liked.isEmpty {
            ContentUnavailableView("No favorites yet", systemImage: "heart", description: Text("Tap the heart on a song to keep it here."))
        } else { TrackList(tracks: liked, reelSong: $reelSong) }
    }

    private func chips<Option: RawRepresentable & Hashable>(_ options: [Option], selection: Binding<Option>) -> some View where Option.RawValue == String {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(options, id: \.self) { option in
                    let selected = option == selection.wrappedValue
                    Button { selection.wrappedValue = option } label: {
                        Text(option.rawValue).font(.subheadline)
                            .padding(.vertical, 5)
                    }.musicButton(prominent: selected).accessibilityAddTraits(selected ? .isSelected : [])
                }
            }
        }.scrollClipDisabled()
    }

    private var highlights: some View {
        let recent = library.tracks.sorted { $0.added > $1.added }
        let hot = recent.filter { $0.plays > 0 }.sorted { $0.plays > $1.plays }
        let popular = hot.isEmpty ? recent : hot
        let tracks = feed == .new ? recent : feed == .liked ? recent.filter(\.favorite) : popular
        let pool = Array((feed == .all ? recent : tracks).prefix(10))
        let featured = feed == .all ? player.current.flatMap { $0.hasArt && !$0.isVideo ? $0 : nil } : nil
        let others = pool.filter { $0.id != featured?.id }
        let covers = others.filter { $0.hasArt && !$0.isVideo }
        let picks = [featured].compactMap { $0 } + covers + others.filter { !$0.hasArt || $0.isVideo }
        return VStack(alignment: .leading, spacing: 16) {
            chips(Feed.allCases, selection: $feed)
            if picks.isEmpty { favorites }
            else {
                Text("For you").font(.title3.weight(.medium))
                ScrollView(.horizontal, showsIndicators: false) {
                    LazyHStack(spacing: 12) {
                        ForEach(picks) { song in
                            Button {
                                player.play(picks.map(\.id), at: picks.firstIndex(of: song) ?? 0)
                            } label: {
                                FeatureCard(song: song)
                                    .containerRelativeFrame(.horizontal) { width, _ in min(width * 0.91, 440) }
                            }.buttonStyle(.plain)
                        }
                    }.scrollTargetLayout()
                }.scrollTargetBehavior(.viewAligned).scrollClipDisabled()
                NavigationLink(value: feed == .liked ? MusicRoute.favorites : feed == .new || hot.isEmpty ? .recent : .mostPlayed) {
                    HStack {
                        Text(feed == .liked ? "Liked Songs" : feed == .new || hot.isEmpty ? "Recently added" : "Popular").font(.title3.weight(.medium))
                        Spacer()
                        Text("Show all").font(.subheadline).foregroundStyle(.secondary)
                        Image(systemName: "chevron.right").font(.caption)
                    }.contentShape(Rectangle())
                }.buttonStyle(.plain)
                TrackList(tracks: Array(tracks.prefix(8)), reelSong: $reelSong)
                    .padding(.top, -10)
            }
        }
    }

    private var header: some View {
        let hour = Calendar.current.component(.hour, from: Date())
        let greeting = hour < 12 ? "Good morning" : hour < 18 ? "Good afternoon" : "Good evening"
        return VStack(alignment: .leading, spacing: 18) {
            HStack(spacing: 10) {
                Menu {
                    Button { settings = true } label: { Label("Music Settings", systemImage: "gearshape") }
                    Button { mode = AppMode.editor.rawValue } label: { Label("Video Editor", systemImage: "film") }
                } label: {
                    Image(systemName: "waveform").font(.title2.bold()).frame(width: 50, height: 50)
                        .liemoGlass(in: Circle(), interactive: true)
                }.accessibilityLabel("Settings and editor")
                Spacer()
                Button { page = .search; searching = true } label: {
                    Image(systemName: "magnifyingglass").frame(width: 46, height: 46).liemoGlass(in: Circle(), interactive: true)
                }.accessibilityLabel("Search")
                Menu {
                    Button { importing = true } label: { Label("Songs and videos", systemImage: "doc.badge.plus") }
                    Button { importingFolder = true } label: { Label("A folder", systemImage: "folder.badge.plus") }
                } label: {
                    Image(systemName: "plus").frame(width: 46, height: 46).liemoGlass(in: Circle(), interactive: true)
                }.accessibilityLabel("Import music")
            }.font(.title3)
            Text(page == .home ? greeting : page == .library ? "Your library" : page.rawValue)
                .font(.system(.title, design: .rounded, weight: .semibold)).accessibilityAddTraits(.isHeader)
        }.padding(.top, 12)
    }

    private var empty: some View {
        VStack(spacing: 14) {
            Image(systemName: "music.note.list").font(.system(size: 40)).foregroundStyle(Theme.muted)
            Text("No music yet").font(.system(size: 20, weight: .semibold))
            Text("Bring in songs and music videos from your files, or a whole folder at once. You can also drop them into the Music folder: Files › On My iPhone › Liemo › Music.")
                .font(.system(size: 15)).foregroundStyle(Theme.muted).multilineTextAlignment(.center)
            HStack(spacing: 10) {
                Button { importing = true } label: { Label("Add songs", systemImage: "doc.badge.plus") }
                    .musicButton(prominent: true)
                Button { importingFolder = true } label: { Label("Add a folder", systemImage: "folder.badge.plus") }
                    .musicButton()
            }
        }
        .frame(maxWidth: .infinity).padding(.vertical, 22).padding(.horizontal, 12)
    }

    private var categories: some View {
        VStack(spacing: 0) {
            ForEach(MusicTab.allCases) { tab in
                NavigationLink(value: tab) {
                    HStack(spacing: 14) {
                        Image(systemName: tab.icon).font(.title2).foregroundStyle(Color(hex: 0xe7bcff)).frame(width: 30)
                        Text(tab.title).font(.title3)
                        Spacer()
                        Image(systemName: "chevron.right").font(.footnote.bold()).foregroundStyle(.tertiary)
                    }
                    .frame(minHeight: 52).contentShape(Rectangle())
                }.buttonStyle(.plain)
                Divider().padding(.leading, 44)
            }
        }
    }

    @ViewBuilder private func content(_ tab: MusicTab) -> some View {
        switch tab {
        case .songs: SongsTab(reelSong: $reelSong)
        case .artists:
            LazyVStack(spacing: 0) {
                ForEach(library.artists, id: \.name) { a in
                    NavigationLink(value: MusicRoute.artist(a.name)) {
                        GroupRow(art: a.tracks.first(where: \.hasArt)?.id, round: true, title: a.name,
                                 sub: "\(a.tracks.count) song\(a.tracks.count == 1 ? "" : "s")")
                    }.buttonStyle(.plain)
                }
            }
        case .albums: AlbumGrid(albums: library.albums)
        case .genres:
            LazyVStack(spacing: 0) {
                ForEach(library.genres, id: \.name) { g in
                    NavigationLink(value: MusicRoute.genre(g.name)) {
                        GroupRow(art: g.tracks.first(where: \.hasArt)?.id, round: false, title: g.name,
                                 sub: "\(g.tracks.count) song\(g.tracks.count == 1 ? "" : "s")")
                    }.buttonStyle(.plain)
                }
            }
        case .playlists: PlaylistsTab()
        case .videos: VideoGrid(reelSong: $reelSong)
        }
    }
}

extension View {
    @ViewBuilder func musicButton(prominent: Bool = false) -> some View {
        if #available(iOS 26, *) {
            if prominent {
                self.buttonStyle(.glassProminent).tint(.white).foregroundStyle(.black)
            } else {
                self.buttonStyle(.glass)
            }
        } else {
            self.buttonStyle(.plain).padding(.horizontal, 14).padding(.vertical, 7)
                .liemoGlass(in: Capsule(), tint: prominent ? .white.opacity(0.25) : nil)
        }
    }
}

private struct FeatureCard: View {
    let song: MusicTrack
    var body: some View {
        GeometryReader { geo in
            HStack(spacing: 10) {
                VStack(alignment: .leading, spacing: 6) {
                    Text(song.title).font(.headline).lineLimit(2)
                    Text(song.artistName).font(.subheadline).foregroundStyle(.secondary).lineLimit(2)
                    Spacer(minLength: 4)
                    Text("Start Listening").font(.subheadline).lineLimit(1).minimumScaleFactor(0.8)
                        .padding(.horizontal, 14).frame(height: 40)
                        .liemoGlass(in: Capsule(), interactive: true)
                }.frame(maxWidth: .infinity, alignment: .leading)
                Artwork(id: song.id, has: song.hasArt, size: min(geo.size.width * 0.44, 148), video: song.isVideo)
                    .clipShape(RoundedRectangle(cornerRadius: 16))
            }
            .padding(16).frame(width: geo.size.width, height: geo.size.height)
            .background(Theme.surface2, in: RoundedRectangle(cornerRadius: 26))
        }.frame(height: 180)
    }
}

enum MusicTab: String, CaseIterable, Identifiable {
    case playlists, artists, albums, songs, videos, genres
    var icon: String {
        switch self {
        case .playlists: "music.note.list"
        case .artists: "music.mic"
        case .albums: "square.stack"
        case .songs: "music.note"
        case .videos: "music.note.tv"
        case .genres: "guitars"
        }
    }
    var id: String { rawValue }
    var title: String { self == .videos ? "Music Videos" : rawValue.capitalized }
}

enum MusicRoute: Hashable {
    case artist(String), album(String), genre(String), playlist(String)
    case recent, mostPlayed, favorites
}

// MARK: - Songs

enum SongSort: String, CaseIterable, Identifiable {
    case title, artist, album, added, plays
    var id: String { rawValue }
    var label: String {
        switch self {
        case .title: "Title"
        case .artist: "Artist"
        case .album: "Album"
        case .added: "Recently added"
        case .plays: "Most played"
        }
    }
    func apply(_ t: [MusicTrack]) -> [MusicTrack] {
        switch self {
        case .title: t.sorted { $0.title.localizedStandardCompare($1.title) == .orderedAscending }
        case .artist: t.sorted { ($0.artistName, $0.albumName, $0.trackNumber) < ($1.artistName, $1.albumName, $1.trackNumber) }
        case .album: t.sorted { ($0.albumName, $0.trackNumber, $0.title) < ($1.albumName, $1.trackNumber, $1.title) }
        case .added: t.sorted { $0.added > $1.added }
        case .plays: t.sorted { $0.plays > $1.plays }
        }
    }
}

private struct SongsTab: View {
    @Binding var reelSong: MusicTrack?
    @AppStorage("music-sort") private var sort = SongSort.title.rawValue

    var body: some View {
        let list = (SongSort(rawValue: sort) ?? .title).apply(MusicLibrary.shared.songs)
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 10) {
                PlayButtons(ids: list.map(\.id))
                Spacer()
                Menu {
                    Picker("Sort", selection: $sort) {
                        ForEach(SongSort.allCases) { Text($0.label).tag($0.rawValue) }
                    }
                } label: {
                    Label((SongSort(rawValue: sort) ?? .title).label, systemImage: "arrow.up.arrow.down")
                        .font(.system(size: 13)).foregroundStyle(Theme.muted)
                }
            }
            if list.isEmpty {
                Text("No songs yet: music videos are under Videos.").font(.system(size: 14)).foregroundStyle(Theme.muted).padding(.vertical, 20)
            }
            TrackList(tracks: list, reelSong: $reelSong)
        }
    }
}

/// Play and Shuffle for a list.
struct PlayButtons: View {
    let ids: [String]
    var body: some View {
        HStack(spacing: 8) {
            Button { MusicPlayer.shared.shuffle = false; MusicPlayer.shared.play(ids) } label: {
                Label("Play", systemImage: "play.fill").font(.system(size: 14, weight: .semibold))
                    .frame(maxWidth: .infinity, minHeight: 44).liemoGlass(in: Capsule(), interactive: true)
            }
            Button { MusicPlayer.shared.play(ids, at: Int.random(in: 0..<max(1, ids.count)), shuffled: true) } label: {
                Label("Shuffle", systemImage: "shuffle").font(.system(size: 14, weight: .semibold))
                    .frame(maxWidth: .infinity, minHeight: 44).liemoGlass(in: Capsule(), interactive: true)
            }
        }
        .disabled(ids.isEmpty)
    }
}

struct TrackList: View {
    let tracks: [MusicTrack]
    @Binding var reelSong: MusicTrack?
    var numbered = false
    var playlist: Playlist? = nil

    var body: some View {
        LazyVStack(spacing: 0) {
            ForEach(Array(tracks.enumerated()), id: \.offset) { i, t in
                TrackRow(track: t, number: numbered ? (t.trackNumber > 0 ? t.trackNumber : i + 1) : nil, reelSong: $reelSong, playlist: playlist, position: i) {
                    MusicPlayer.shared.play(tracks.map(\.id), at: i)
                }
            }
        }
    }
}

struct TrackRow: View {
    let track: MusicTrack
    var number: Int? = nil
    @Binding var reelSong: MusicTrack?
    var playlist: Playlist? = nil
    var position = 0
    let play: () -> Void
    @State private var editing = false
    @State private var hookEditing = false
    @State private var deleting = false
    @State private var naming = false
    @State private var newName = ""

    var body: some View {
        let isCurrent = MusicPlayer.shared.current?.id == track.id
        HStack(spacing: 12) {
            Button { if isCurrent { MusicPlayer.shared.toggle() } else { play() } } label: {
                HStack(spacing: 12) {
                    if let number {
                        Text("\(number)").font(.system(size: 14).monospacedDigit()).foregroundStyle(Theme.muted).frame(width: 26)
                    } else {
                        Artwork(id: track.id, has: track.hasArt, size: 58, video: track.isVideo).clipShape(RoundedRectangle(cornerRadius: 12))
                    }
                    VStack(alignment: .leading, spacing: 3) {
                        HStack(spacing: 5) {
                            if isCurrent { Image(systemName: "waveform").font(.system(size: 12)).foregroundStyle(Color(hex: 0xe7bcff)) }
                            Text(track.title).font(.system(size: 16, weight: .medium)).lineLimit(1)
                                .foregroundStyle(isCurrent ? Color(hex: 0xe7bcff) : Theme.ink)
                            if track.favorite { Image(systemName: "heart.fill").font(.system(size: 10)).foregroundStyle(Color(hex: 0xe7bcff)) }
                        }
                        Text(track.artistName).font(.subheadline).foregroundStyle(.white.opacity(0.62)).lineLimit(1)
                    }
                    Spacer(minLength: 0)
                    Text(clock(track.duration)).font(.system(size: 12).monospacedDigit()).foregroundStyle(Theme.muted)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            Menu { actions } label: {
                Image(systemName: isCurrent && MusicPlayer.shared.playing ? "pause.fill" : "play.fill")
                    .font(.body).frame(width: 44, height: 44)
                    .liemoGlass(in: Circle(), interactive: true)
            } primaryAction: {
                if isCurrent { MusicPlayer.shared.toggle() } else { play() }
            }
            .menuIndicator(.hidden)
            .accessibilityLabel(isCurrent && MusicPlayer.shared.playing ? "Pause" : "Play")
            .accessibilityHint("Hold for song options")
        }
        .padding(.vertical, 8)
        .contextMenu { actions }
        .sheet(isPresented: $editing) { TrackInfoEditor(track: track).preferredColorScheme(.dark) }
        .sheet(isPresented: $hookEditing) { HookEditor(track: track).preferredColorScheme(.dark) }
        .confirmationDialog("Delete “\(track.title)”?", isPresented: $deleting, titleVisibility: .visible) {
            Button("Delete the file", role: .destructive) { MusicLibrary.shared.delete(track) }
        } message: { Text("The file goes from Liemo's Music folder and every playlist.") }
        .alert("New playlist", isPresented: $naming) {
            TextField("Name", text: $newName)
            Button("Cancel", role: .cancel) {}
            Button("Create") { MusicLibrary.shared.newPlaylist(newName, tracks: [track.id]) }
        }
    }

    @ViewBuilder private var actions: some View {
        Button { MusicPlayer.shared.playNext([track.id]) } label: { Label("Play next", systemImage: "text.insert") }
        Button { MusicPlayer.shared.addToQueue([track.id]) } label: { Label("Add to queue", systemImage: "text.append") }
        Menu {
            Button { newName = ""; naming = true } label: { Label("New playlist…", systemImage: "plus") }
            ForEach(MusicLibrary.shared.playlists) { p in
                Button(p.name) { MusicLibrary.shared.add([track.id], to: p) }
            }
        } label: { Label("Add to playlist", systemImage: "music.note.list") }
        Button {
            var t = track
            t.favorite.toggle()
            MusicLibrary.shared.update(t)
        } label: { Label(track.favorite ? "Unfavorite" : "Favorite", systemImage: track.favorite ? "heart.slash" : "heart") }
        Divider()
        Button { hookEditing = true } label: { Label("The hook…", systemImage: "repeat") }
        if !track.isVideo {
            Button { reelSong = track } label: { Label("Make a reel with it", systemImage: "wand.and.stars") }
        }
        Button { editing = true } label: { Label("Edit info", systemImage: "pencil") }
        ShareLink(item: track.url) { Label("Share", systemImage: "square.and.arrow.up") }
        if let playlist {
            Button(role: .destructive) {
                var p = playlist
                if p.tracks.indices.contains(position) { p.tracks.remove(at: position) }
                MusicLibrary.shared.setPlaylist(p)
            } label: { Label("Remove from playlist", systemImage: "minus.circle") }
        }
        Button(role: .destructive) { deleting = true } label: { Label("Delete", systemImage: "trash") }
    }
}

struct GroupRow: View {
    let art: String?
    let round: Bool
    let title: String
    let sub: String
    var body: some View {
        HStack(spacing: 12) {
            Artwork(id: art ?? "", has: art != nil, size: 50, round: round)
            VStack(alignment: .leading, spacing: 3) {
                Text(title).font(.system(size: 15, weight: .medium)).lineLimit(1)
                Text(sub).font(.system(size: 12)).foregroundStyle(Theme.muted)
            }
            Spacer()
            Image(systemName: "chevron.right").font(.system(size: 13)).foregroundStyle(Theme.muted)
        }
        .padding(.vertical, 6)
        .contentShape(Rectangle())
    }
}

/// A song's cover, or a quiet placeholder.
struct Artwork: View {
    let id: String
    let has: Bool
    let size: CGFloat
    var round = false
    var video = false
    @State private var image: UIImage?

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: round ? size / 2 : max(5, size * 0.045))
        ZStack {
            shape.fill(Theme.surface3)
            if let image {
                Image(uiImage: image).resizable().scaledToFill()
            } else {
                let palettes: [UInt32] = [0x8966e5, 0x3aaf9c, 0xf07185, 0xc2a14b, 0x437dbb]
                let hue = Color(hex: palettes[id.utf8.reduce(0) { $0 + Int($1) } % palettes.count])
                hue
                Image(systemName: video ? "film" : "waveform").font(.system(size: size * 0.36)).foregroundStyle(.white.opacity(0.78))
            }
        }
        .frame(width: size, height: size)
        .clipShape(shape)
        .task(id: "\(id)-\(MusicLibrary.shared.artStamp)") {
            guard has, !id.isEmpty else { image = nil; return }
            let i = id
            image = await Task.detached { ArtCache.shared.image(i) }.value
        }
    }
}

// MARK: - Albums, videos, playlists

private struct AlbumGrid: View {
    let albums: [(key: String, name: String, artist: String, tracks: [MusicTrack])]
    var body: some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 150), spacing: 14)], spacing: 18) {
            ForEach(albums, id: \.key) { a in
                NavigationLink(value: MusicRoute.album(a.key)) {
                    VStack(alignment: .leading, spacing: 6) {
                        GeometryReader { g in
                            Artwork(id: a.tracks.first(where: \.hasArt)?.id ?? "", has: a.tracks.contains(where: \.hasArt), size: g.size.width)
                        }
                        .aspectRatio(1, contentMode: .fit)
                        Text(a.tracks.count == 1 && a.tracks.first?.album.isEmpty == true ? a.tracks[0].title : a.name).font(.system(size: 15, weight: .medium)).lineLimit(1)
                        Text(a.artist).font(.system(size: 12)).foregroundStyle(Theme.muted).lineLimit(1)
                    }
                }
                .buttonStyle(.plain)
            }
        }
    }
}

private struct VideoGrid: View {
    @Binding var reelSong: MusicTrack?
    var body: some View {
        let list = MusicLibrary.shared.videos.sorted { $0.title.localizedStandardCompare($1.title) == .orderedAscending }
        if list.isEmpty {
            Text("No music videos yet. Add .mp4 or .mov files and they show up here.")
                .font(.system(size: 14)).foregroundStyle(Theme.muted).padding(.vertical, 20)
        }
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 160), spacing: 14)], spacing: 16) {
            ForEach(Array(list.enumerated()), id: \.element.id) { i, t in
                Button { MusicPlayer.shared.play(list.map(\.id), at: i) } label: {
                    VStack(alignment: .leading, spacing: 6) {
                        ZStack {
                            RoundedRectangle(cornerRadius: 10).fill(Theme.surface3)
                            if let img = ArtCache.shared.image(t.id) {
                                Image(uiImage: img).resizable().scaledToFill()
                            }
                            Image(systemName: "play.circle.fill").font(.system(size: 30)).foregroundStyle(.white.opacity(0.9))
                        }
                        .aspectRatio(16 / 9, contentMode: .fit)
                        .clipShape(RoundedRectangle(cornerRadius: 10))
                        Text(t.title).font(.system(size: 14, weight: .medium)).lineLimit(1)
                        Text(t.artistName).font(.system(size: 12)).foregroundStyle(Theme.muted).lineLimit(1)
                    }
                }
                .buttonStyle(.plain)
            }
        }
    }
}

private struct PlaylistsTab: View {
    @State private var importingLink = false
    @State private var naming = false
    @State private var name = ""
    var body: some View {
        let lib = MusicLibrary.shared
        LazyVStack(spacing: 0) {
            Button { name = ""; naming = true } label: {
                HStack(spacing: 12) {
                    Image(systemName: "plus").font(.system(size: 18)).frame(width: 50, height: 50)
                        .background(Theme.surface2, in: RoundedRectangle(cornerRadius: 6))
                    Text("New playlist").font(.system(size: 15, weight: .medium))
                    Spacer()
                }
                .padding(.vertical, 6).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            Button { importingLink = true } label: {
                Label("Match Spotify link", systemImage: "link")
                    .font(.subheadline.weight(.medium)).padding(.vertical, 14)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .sheet(isPresented: $importingLink) { SpotifyMatchSheet() }
            smart(.favorites, "Favorites", "heart.fill", lib.tracks.filter(\.favorite).count)
            smart(.recent, "Recently added", "clock", min(50, lib.tracks.count))
            smart(.mostPlayed, "Most played", "flame", lib.tracks.filter { $0.plays > 0 }.prefix(50).count)
            ForEach(lib.playlists) { p in
                NavigationLink(value: MusicRoute.playlist(p.id)) {
                    GroupRow(art: p.tracks.lazy.compactMap { lib.track($0) }.first(where: \.hasArt)?.id, round: false,
                             title: p.name, sub: "\(p.tracks.count) song\(p.tracks.count == 1 ? "" : "s")")
                }
                .buttonStyle(.plain)
                .contextMenu {
                    Button(role: .destructive) { lib.deletePlaylist(p) } label: { Label("Delete playlist", systemImage: "trash") }
                }
            }
        }
        .alert("New playlist", isPresented: $naming) {
            TextField("Name", text: $name)
            Button("Cancel", role: .cancel) {}
            Button("Create") { lib.newPlaylist(name) }
        }
    }

    private func smart(_ r: MusicRoute, _ title: String, _ icon: String, _ count: Int) -> some View {
        NavigationLink(value: r) {
            HStack(spacing: 12) {
                Image(systemName: icon).font(.system(size: 18)).frame(width: 50, height: 50)
                    .background(Theme.surface2, in: RoundedRectangle(cornerRadius: 6))
                VStack(alignment: .leading, spacing: 3) {
                    Text(title).font(.system(size: 15, weight: .medium))
                    Text("\(count) song\(count == 1 ? "" : "s")").font(.system(size: 12)).foregroundStyle(Theme.muted)
                }
                Spacer()
                Image(systemName: "chevron.right").font(.system(size: 13)).foregroundStyle(Theme.muted)
            }
            .padding(.vertical, 6).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}

// MARK: - Pages

/// An artist, album, genre or playlist: its songs with Play and Shuffle.
struct MusicListPage: View {
    let route: MusicRoute
    @Binding var reelSong: MusicTrack?
    @State private var renaming = false
    @State private var name = ""
    @State private var editing = false

    var body: some View {
        let lib = MusicLibrary.shared
        let (title, sub, tracks, numbered, playlist) = resolve(lib)
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                VStack(spacing: 8) {
                    Artwork(id: tracks.first(where: \.hasArt)?.id ?? "", has: tracks.contains(where: \.hasArt), size: 212,
                            round: { if case .artist = route { return true } else { return false } }())
                        .shadow(color: .black.opacity(0.35), radius: 12, y: 6).padding(.bottom, 8)
                    Text(title).font(.title2.bold()).lineLimit(2)
                    Text(sub).font(.subheadline).foregroundStyle(.secondary)
                }
                .multilineTextAlignment(.center).frame(maxWidth: .infinity)
                PlayButtons(ids: tracks.map(\.id))
                if let playlist, editing {
                    List {
                        ForEach(Array(playlist.tracks.enumerated()), id: \.offset) { _, id in
                            Text(lib.track(id)?.title ?? "Missing song")
                        }
                        .onMove { from, to in
                            var p = playlist
                            p.tracks.move(fromOffsets: from, toOffset: to)
                            lib.setPlaylist(p)
                        }
                        .onDelete { off in
                            var p = playlist
                            p.tracks.remove(atOffsets: off)
                            lib.setPlaylist(p)
                        }
                        .listRowBackground(Theme.surface1)
                    }
                    .environment(\.editMode, .constant(.active))
                    .scrollContentBackground(.hidden)
                    .frame(minHeight: CGFloat(playlist.tracks.count) * 46 + 20)
                } else {
                    TrackList(tracks: tracks, reelSong: $reelSong, numbered: numbered, playlist: playlist)
                }
            }
            .padding(.horizontal, 16)
            .padding(.bottom, 12)
        }
        .background(Theme.bg.ignoresSafeArea())
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            if let playlist {
                ToolbarItem(placement: .primaryAction) {
                    Menu {
                        Button { editing.toggle() } label: { Label(editing ? "Done" : "Reorder and remove", systemImage: "arrow.up.arrow.down") }
                        Button { name = playlist.name; renaming = true } label: { Label("Rename", systemImage: "pencil") }
                        Button { MusicPlayer.shared.addToQueue(playlist.tracks) } label: { Label("Add to queue", systemImage: "text.append") }
                        Button(role: .destructive) { lib.deletePlaylist(playlist) } label: { Label("Delete playlist", systemImage: "trash") }
                    } label: { Image(systemName: "ellipsis.circle") }
                }
            }
        }
        .alert("Rename playlist", isPresented: $renaming) {
            TextField("Name", text: $name)
            Button("Cancel", role: .cancel) {}
            Button("Rename") { if var p = playlist { p.name = name; lib.setPlaylist(p) } }
        }
    }

    private func resolve(_ lib: MusicLibrary) -> (String, String, [MusicTrack], Bool, Playlist?) {
        func count(_ t: [MusicTrack]) -> String {
            let mins = Int(t.reduce(0) { $0 + $1.duration } / 60)
            return "\(t.count) song\(t.count == 1 ? "" : "s") · \(mins) min"
        }
        switch route {
        case .artist(let a):
            let t = lib.songs.filter { $0.artistName == a }.sorted { ($0.albumName, $0.trackNumber, $0.title) < ($1.albumName, $1.trackNumber, $1.title) }
            return (a, count(t), t, false, nil)
        case .album(let key):
            let t = MusicLibrary.albumOrder(lib.songs.filter { $0.albumKey == key })
            let parts = key.components(separatedBy: "\u{1}")
            let year = t.map(\.year).max() ?? 0
            return (t.count == 1 && t.first?.album.isEmpty == true ? t[0].title : parts[0], [parts.count > 1 ? parts[1] : "", year > 0 ? String(year) : "", count(t)].filter { !$0.isEmpty }.joined(separator: " · "), t, true, nil)
        case .genre(let g):
            let t = SongSort.artist.apply(lib.songs.filter { $0.genreName == g })
            return (g, count(t), t, false, nil)
        case .playlist(let id):
            let p = lib.playlists.first { $0.id == id }
            let t = (p?.tracks ?? []).compactMap { lib.track($0) }
            return (p?.name ?? "Playlist", count(t), t, false, p)
        case .recent:
            let t = Array(lib.tracks.sorted { $0.added > $1.added }.prefix(50))
            return ("Recently added", count(t), t, false, nil)
        case .mostPlayed:
            let t = Array(lib.tracks.filter { $0.plays > 0 }.sorted { $0.plays > $1.plays }.prefix(50))
            return ("Most played", count(t), t, false, nil)
        case .favorites:
            let t = lib.tracks.filter(\.favorite)
            return ("Favorites", count(t), t, false, nil)
        }
    }
}

private struct SearchResults: View {
    let query: String
    @Binding var reelSong: MusicTrack?
    var body: some View {
        let lib = MusicLibrary.shared
        let q = query.lowercased()
        let tracks = lib.tracks.filter { "\($0.title) \($0.artist) \($0.album) \($0.genre)".lowercased().contains(q) }
        let artists = lib.artists.filter { $0.name.lowercased().contains(q) }
        let albums = lib.albums.filter { $0.name.lowercased().contains(q) }
        VStack(alignment: .leading, spacing: 10) {
            if !artists.isEmpty {
                Text("Artists").font(.system(size: 13, weight: .semibold)).foregroundStyle(Theme.muted)
                ForEach(artists.prefix(5), id: \.name) { a in
                    NavigationLink(value: MusicRoute.artist(a.name)) {
                        GroupRow(art: a.tracks.first(where: \.hasArt)?.id, round: true, title: a.name, sub: "\(a.tracks.count) songs")
                    }.buttonStyle(.plain)
                }
            }
            if !albums.isEmpty {
                Text("Albums").font(.system(size: 13, weight: .semibold)).foregroundStyle(Theme.muted)
                ForEach(albums.prefix(5), id: \.key) { a in
                    NavigationLink(value: MusicRoute.album(a.key)) {
                        GroupRow(art: a.tracks.first(where: \.hasArt)?.id, round: false, title: a.name, sub: a.artist)
                    }.buttonStyle(.plain)
                }
            }
            if !tracks.isEmpty {
                Text("Songs").font(.system(size: 13, weight: .semibold)).foregroundStyle(Theme.muted)
                TrackList(tracks: tracks, reelSong: $reelSong)
            }
            if tracks.isEmpty && artists.isEmpty && albums.isEmpty {
                Text("Nothing called “\(query)”.").font(.system(size: 14)).foregroundStyle(Theme.muted).padding(.vertical, 20)
            }
        }
    }
}

// MARK: - Mini player

struct MiniPlayer: View {
    let open: () -> Void
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        let p = MusicPlayer.shared
        if let t = p.current {
            HStack(spacing: 12) {
                Artwork(id: t.id, has: t.hasArt, size: 40, video: t.isVideo)
                VStack(alignment: .leading, spacing: 2) {
                    Text(t.title).font(.system(size: 16, weight: .medium)).lineLimit(1)
                    HStack(spacing: 6) {
                        Text(t.artistName).font(.system(size: 12)).foregroundStyle(Theme.muted).lineLimit(1)
                        if !p.sound.isNormal { Text(String(format: "%.2g×", p.sound.speed)).font(.system(size: 10, weight: .semibold)).padding(.horizontal, 5).background(Theme.surface3, in: Capsule()) }
                        if p.looping { Image(systemName: "repeat").font(.system(size: 10, weight: .bold)).foregroundStyle(Color(hex: 0xe7bcff)) }
                    }
                }
                Spacer(minLength: 0)
                Button { p.toggle() } label: {
                    Image(systemName: p.playing ? "pause.fill" : "play.fill")
                        .font(.system(size: 20))
                        .contentTransition(reduceMotion ? .identity : .symbolEffect(.replace))
                        .animation(reduceMotion ? nil : .snappy(duration: 0.22), value: p.playing)
                        .frame(width: 40, height: 40)
                }
                .accessibilityLabel(p.playing ? "Pause" : "Play")
                Button { p.next() } label: { Image(systemName: "forward.fill").font(.system(size: 21)).frame(width: 44, height: 40) }
                    .accessibilityLabel("Next")
            }
            .foregroundStyle(Theme.ink)
            .padding(.leading, 10).padding(.trailing, 14).padding(.vertical, 9)
            .liemoGlass(in: RoundedRectangle(cornerRadius: 29))
            .contentShape(Rectangle())
            .onTapGesture(perform: open)
        }
    }
}

func clock(_ t: Double) -> String {
    guard t.isFinite, t >= 0 else { return "0:00" }
    let s = Int(t.rounded(.down))
    return s >= 3600 ? String(format: "%d:%02d:%02d", s / 3600, s / 60 % 60, s % 60) : String(format: "%d:%02d", s / 60, s % 60)
}

// Read only the public embed's track metadata. Never load the web player or preview URLs.
private struct SpotifyCollection: Decodable {
    struct Entry: Decodable {
        let title: String
        let subtitle: String?
    }
    let title: String
    let trackList: [Entry]

    static func endpoint(_ input: String) -> URL? {
        guard let url = URL(string: input.trimmingCharacters(in: .whitespacesAndNewlines)),
              url.scheme == "https", url.host == "open.spotify.com" else { return nil }
        var path = url.path.split(separator: "/")
        if path.first?.hasPrefix("intl-") == true { path.removeFirst() }
        guard path.count == 2, ["album", "playlist"].contains(path[0]),
              path[1].count == 22, path[1].allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber) }) else { return nil }
        return URL(string: "https://open.spotify.com/embed/\(path[0])/\(path[1])")
    }

    static func parse(_ html: String) throws -> Self {
        guard let tag = html.range(of: "id=\"__NEXT_DATA__\""),
              let start = html[tag.upperBound...].firstIndex(of: ">"),
              let end = html[start...].range(of: "</script>") else { throw URLError(.cannotParseResponse) }
        struct Page: Decodable {
            struct Props: Decodable {
                struct State: Decodable {
                    struct DataRoot: Decodable {
                        struct Root: Decodable { let entity: SpotifyCollection }
                        let data: Root
                    }
                    let state: DataRoot
                }
                let pageProps: State
            }
            let props: Props
        }
        let json = Data(html[html.index(after: start)..<end.lowerBound].utf8)
        return try JSONDecoder().decode(Page.self, from: json).props.pageProps.state.data.entity
    }

    func matches(_ songs: [MusicTrack]) -> [String?] {
        func key(_ value: String) -> String {
            value.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: .current)
                .filter { $0.isLetter || $0.isNumber }
        }
        let byTitle = Dictionary(grouping: songs) { key($0.title) }
        return trackList.map { entry in
            let artist = key(entry.subtitle ?? "")
            guard !artist.isEmpty, !key(entry.title).isEmpty else { return nil }
            let candidates = byTitle[key(entry.title)]?.filter { key($0.artist) == artist } ?? []
            return candidates.count == 1 ? candidates.first?.id : nil
        }
    }
}

private struct SpotifyMatchSheet: View {
    @Environment(\.dismiss) private var dismiss
    @State private var link = ""
    @State private var request: URL?
    @State private var collection: SpotifyCollection?
    @State private var message = ""

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField("Spotify album or playlist URL", text: $link)
                        .keyboardType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled()
                        .disabled(request != nil)
                        .onChange(of: link) { collection = nil; message = "" }
                    if request != nil { ProgressView("Checking tracks…") }
                    else {
                        Button("Preview matches") {
                            collection = nil
                            request = SpotifyCollection.endpoint(link)
                            message = request == nil ? "Paste an open.spotify.com album or playlist link." : ""
                        }
                    }
                    if !message.isEmpty { Text(message).font(.footnote) }
                } footer: {
                    Text("Uses Spotify’s public preview, which may omit tracks. Only songs already in your library with a unique title and artist match are added. No audio is downloaded.")
                }
                if let collection {
                    let library = MusicLibrary.shared
                    let matches = collection.matches(library.songs)
                    let ids = matches.compactMap { $0 }
                    Section(collection.title) {
                        Button("Create playlist (\(ids.count) of \(matches.count) matched)") {
                            library.newPlaylist(collection.title, tracks: ids)
                            dismiss()
                        }.disabled(ids.isEmpty)
                        ForEach(matches.indices, id: \.self) { i in
                            let entry = collection.trackList[i]
                            Label {
                                VStack(alignment: .leading) {
                                    Text(entry.title)
                                    Text(entry.subtitle ?? "").foregroundStyle(.secondary).font(.caption)
                                }
                            } icon: {
                                Image(systemName: matches[i] == nil ? "minus.circle" : "checkmark.circle.fill")
                                    .accessibilityLabel(matches[i] == nil ? "Unmatched" : "Matched")
                            }
                        }
                    }
                }
            }
            .navigationTitle("Match Spotify link")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { Button("Cancel") { dismiss() } }
            .task(id: request) {
                guard let request else { return }
                defer { self.request = nil }
                do {
                    let (data, response) = try await URLSession.shared.data(for: URLRequest(url: request, timeoutInterval: 15))
                    guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw URLError(.badServerResponse) }
                    let result = try SpotifyCollection.parse(String(decoding: data, as: UTF8.self))
                    guard !result.trackList.isEmpty else { throw URLError(.zeroByteResource) }
                    collection = result
                } catch {
                    message = "Couldn’t read this preview. Check your connection and that the link is public."
                }
            }
        }
    }
}
