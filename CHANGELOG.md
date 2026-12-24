# Changelog

What's new in each Liemo release, on the Mac, Windows, Linux, iPhone and iPad.

## Unreleased

## 0.10.9

### Music on iPhone and iPad
- Fixed an issue where the mini player and navigation bar covered the last song in a list. You can now scroll the entire row into view and tap Play.

## 0.10.8

### Music on iPhone and iPad
- Seek with a simple progress bar and draggable handle. Tap any timed lyric to jump to that line or browse freely and return to the current verse.
- Browse featured tracks, favorites and playlists from a redesigned Home and Library with native Liquid Glass controls on iOS 26.

## 0.10.7

### Music on iPhone and iPad
- Tap a synced lyric to jump to that line. Scroll freely and tap Follow lyrics to return to the current line.
- Find lyrics for all songs in Music Settings and track how many have synced or plain lyrics. Folder imports now keep LRC files.
- Preview a public Spotify album or playlist link and create a playlist from matching songs already on your device. Public previews may omit tracks.

## 0.10.6

### New
- **Effect layer**: an Overlays card you place on a lane above your footage like any clip. Its effects change everything below it for as long as it lasts, so a split-second flash can be trimmed and dragged anywhere. It starts as a 0.5 s negative flick; Strength, fades and masks shape it.
- **Negative** effect: flips every colour, on any clip or effect layer.

## 0.10.5

### Better
- **Page bar at the bottom**: Assemble, Edit, Image, Look, Sound and Export moved from the title bar to a slim bar along the bottom of the editor.
- **Crop leaves empty space**: cropping now cuts the picture away and shows what's underneath, instead of zooming the rest to fill the frame. Crop handles line up with the result. Clips cropped in earlier versions will show the empty space too.
- **Freeze frame within reach**: a Freeze button in the timeline toolbar and the ⇧F shortcut hold the frame under the playhead for 2 seconds, then the clip plays on.

### Fixed
- The Library, Timeline and Inspector toggles now work on the Assemble, Image, Look and Sound pages.

## 0.10.4

### Better
- **Full-frame picture layering**: Layer is the default timeline mode. Dropping or moving a picture onto an occupied main video lane creates a full-frame lane above without trimming either clip. When a video lands on a still, the still moves above and the video stays underneath. Insert and Overwrite remain available in the timeline toolbar.

## 0.10.3

### New
- **Cine3 timeline handoff**: export an OpenTimelineIO cut from desktop with `liemo cine3-export`, or share it from the iPhone, iPad and Android project menus. Media paths and source timing are included; Liemo-specific effects and text are carried as metadata for recreation in Cine3.

### New
- **Image page**: Resolve-style workspace pages (Assemble · Edit · Image · Look · Sound · Export)
  with a dedicated Image page for framing work — crop, rounded corners, flip and cutout.
- **Source crop** on photos, video and stills: L/R/T/B fractions in the inspector, interactive
  crop handles on the Image page (Shift locks aspect; double-click resets), and `crop` on
  `update_clip` for AI edits. Distinct from mask corners and from scale.
- **Corner presets** (None / Round / Pill / Circle) plus Flip H/V buttons in the Transform group.

### Better
- **Timeline repositioning (Resolve-like)**: dragging a clip keeps the time you drop it on
  (no half-clip jump). Overlay tracks **Place on Top** when you drag onto a busy span — a new
  overlay lane is created above, so stills and overlays stack instead of shoving neighbours.
  Main video (V1) still follows Insert / Overwrite. Default edit mode is Overwrite.
- **Easier track targeting and snap**: vertical drops pick the nearest lane; snap pull is
  tighter; picture/overlay moves no longer magnetize to every music beat; hold ⌥ while
  dragging for free placement (or toggle Snap with N).
- **Sharp preview at Fit**: the stage renders at the window's real pixel density even when
  zoom is Fit, so dropped photos no longer look soft until you switch to 2×.
- **Imports are copied in**: dropped photos, video and audio are kept under Liemo's data folder,
  so TemporaryItems screenshots (and files you later move) still show after relaunch instead of
  a black stage. Selection handles on non-V1 pictures follow the letterboxed image, not the empty bars.

## 0.10.0

### New
- **A music player on iPhone and iPad**: tap ♪ on the projects screen to switch Liemo into a
  music player (and Editor to switch back). It starts empty: add songs, music videos or whole
  folders from Files, or drop them into Files › On My iPhone › Liemo › Music. Browse by song,
  artist, album, genre, playlist and video; search; queue, shuffle, repeat, a sleep timer, the
  lock screen and Control Center, and it keeps playing with the screen off.
- **Rework any song as it plays**: speed, pitch (with or without following the speed, like a
  record), reverb and room, bass and treble, with presets like Sped up, Nightcore, Slowed +
  reverb and Lo-fi. Liemo can remember each song's own sound.
- **Loop the hook**: Liemo finds the part of a song that hits and loops it seamlessly. Pick it
  again on the song's waveform, set its length in bars, or let Liemo find it.
- **Make a reel from your music**: any song in the player opens Quick reel with that song ready,
  lyrics included.
- **Liemo for Android** (early): projects, the editor with its timeline, preview and inspector,
  the library, Quick reel and export, on the same engine as every other Liemo.

### Fixed
- On iPhone and iPad, resizing or trimming a clip no longer fails with “Missing "project"”, and
  dragging a clip's edge no longer jiggles.
- Projects keep their pictures, music and sound effects after an app update (iOS moves an app's
  folder when it updates; Liemo now finds the files again).
- Captions draw every letter: when a caption's font lacks one, iPhone and Android fall back on
  the system's fonts instead of a box. Invisible characters from pasted lyrics are ignored.
- Clips and captions laid end to end (Quick reel, the MCP tools) no longer overlap by a sliver
  and stack onto extra rows.

## 0.9.1

### New
- **As many overlays as you like**: drop an overlay where another one already sits and Liemo
  puts it on a new overlay track above, so layers stack without pushing each other along.
- **Text anywhere in the stack**: titles can go on any overlay track and tracks can be moved in
  front of or behind each other, so text can sit between two overlays. On iPhone and iPad, press
  and hold a track and choose Move up (in front) or Move down (behind).

### Better
- On iPhone and iPad, the timeline scrolls properly with many layers: overlapping main-video
  clips no longer hang off the bottom, and swiping up and down works even over a selected clip.

## 0.9.0

### New
- **Trim tools, like Resolve's**: the timeline has a Select · Trim · Blade switcher (A, T, B).
  With Trim, drag an edge to **ripple** (the rest of the track follows), ⌥-drag a cut to
  **roll** it, drag a clip to **slip** its footage in place, or ⌥-drag it to **slide** it
  between its neighbours. Blade cuts a clip wherever you click. On iPhone and iPad, pick
  Ripple, Roll, Slip or Slide from the new Trim button when a clip is selected.
- **Font swap**: a text animation that flicks through fonts many times a second.
- **Word inside**: put the same word again, smaller and in its own font and colour, in the
  middle of big text. There's a preset for it, and for Font swap.
- **Keyframes on iPhone and iPad**: a diamond beside position, scale, rotation, opacity, volume,
  effect strength and text settings adds a keyframe at the playhead.
- **More to animate**: text size, height, 3D tilt, outline width and the inside word's size
  now take keyframes.

### Better
- A titles track can now move between video tracks, so text can sit behind a cut-out subject.
  Right-click (or press and hold on iPhone and iPad) a track and choose Move down (behind).

## 0.8.0

### New
- **Earshot sound bank**: 252 sound effects made in code ship with Liemo. Search them in the SFX
  panel and drop them on the timeline. No download or account needed.
- **Dither text**: a new Stylize effect that draws the picture out of your own words. You can
  set the letter size, dither, contrast, shadow letters, scramble, ink and background, and
  invert it.
- **Pick the subject for Remove background**: click one object in the preview and only that one
  is kept, not every subject in the frame. Click again any time to pick a different one.
- **Glass text** on the glyphs themselves, for titles and captions.
- **Captions**: an invert option keeps them readable on any footage, and you can now set where
  they sit and how big they are.

### Better
- Resizing and trimming clips no longer hold up the editor.
- Zooming the timeline no longer blanks the filmstrip.
- Effects with text settings show up as text fields over MCP too.

## 0.7.0

- Song directory with lyrics, grid flash transition and liquid glass text.
