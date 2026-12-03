# Native desktop: the GPU engine, the UI toolkit and the port plan

`native/` is Mochy drawn straight onto the GPU with wgpu instead of in a webview. The Tauri app and
its webview code (`ui/`) are gone, and the Inter fonts moved to `native/assets/fonts`. Wherever this
note mentions the webview, `styles.css` or a `.js` file, that's history from when the port was
matching it. The backend lives in `core/` (the `mochy-core` crate).

Done so far:

- the drawing engine,
- the shared backend crate,
- the UI toolkit (layout, input, animation, icons),
- the app shell, matching `styles.css`,
- a real home page from YouTube Music, with real lyrics for a picked song.

Not done: audio, the other pages, and a text field.

## Running it

```bash
cd native
cargo run                                        # opens the window
cargo run -- --snapshot out.png --scale 2        # renders one frame to a png, no window
cargo run -- --bench 150 --scale 2               # times frames, CPU and GPU together
cargo test                                       # engine, toolkit and layout tests
```

`--snapshot` is the quickest way to check a visual change: render it, then look at the png. It
takes the shell's state too:

- `--sidebar` and `--pane queue|lyrics` open the rail and the pane.
- `--tab library|search` switches the page.
- `--scroll y` scrolls the home page.
- `--size 800x620` checks a breakpoint.
- `--pointer x,y` shows a hover.
- `--pick` picks the first song on the home page, once it loads.

Snapshots wait for the real home feed, its covers, and any lyrics, for up to 20 seconds. YouTube
serves a different home each time, so some feeds have no songs to pick.

## How a frame is drawn

1. **Record.** App code calls `Scene` methods in paint order: shapes, images, text, `push_layer`,
   `backdrop`, `shader`. Nothing touches the GPU yet.
2. **Plan.** `Renderer::plan` walks the recording and turns each layer, blur, glow and piece of glass
   into passes. Offscreen textures come from a pool and are reused frame to frame. Every pass's
   numbers go into one uniform buffer, reached through dynamic offsets.
3. **Schedule.** `schedule.rs` reorders passes by what they read and write. Layer contents and their
   effects run first, so the frame's own draws can share one render pass. Only glass forces a
   break, because it really does read the frame drawn so far.
4. **Encode.** Everything goes into one command buffer. The frame lives in its own texture, then a
   last pass copies it into the window. That texture is also what `--snapshot` reads back.

Colours are blended premultiplied, in sRGB rather than linear light, the same way CSS and Android
blend. A port that looks different from the phone is a bug, not a colour-space choice.

## The effects, and where each came from on Android

| Desktop | Android source | Notes |
|---|---|---|
| `Layer::blur(r)` | `BlurEffectCache`, `glassDownscale` | Same radius convention (sigma = 0.57735 r + 0.5). Wide blurs drop to 1/2, 1/4, 1/8 resolution first, then run a separable Gaussian that reads two texels per bilinear tap. |
| `Backdrop::blur(rect, r)` | `GlassPillBackground` | Glass: what's under `rect`, blurred, saturated, clipped to the rounded shape. CSS `blur(28px) saturate(180%)` is radius 48 here. |
| `Backdrop::progressive(rect, r, Edge)` | `ProgressiveBlur.kt` | Same three-band plan and the same variable-blur shader, ported to WGSL. Two deliberate changes, below. |
| `Glow::under` / `Glow::add` | the lyric line's text shadow, `HomeTopGlow` | A blurred copy of the layer, tinted, under or over it. `strength` boosts the glow's alpha, so thin text still shows one. |
| `Glow::bloom(r, threshold)` | (new) | Only what's brighter than the threshold blurs and adds back. |
| `Layer::shader(effect)` | `RenderEffect.createRuntimeShaderEffect` | An AGSL shader with `uniform shader content` reading the layer. |
| `Scene::shader(rect, effect)` | shader brushes | AGSL as paint. `shader_scaled` runs it at a fraction of the resolution. |
| `Scene::soft(rect, radius, feather, color)` | (new) | A drop shadow as one feathered quad, with no blur pass. |

### Progressive blur: two changes from the phone

- **Bands capture before any of them draw.** Android redraws the content into each band, so every
  band sees clean pixels. Here bands read the frame, and reading one band at a time would blur
  the previous band's result a second time. That left a visible step where bands met, so all
  captures now happen first.
- **No pre-blur unless the blur is huge.** Android spaces its 25 taps a quarter sigma apart and
  pre-blurs the whole band so wide gaps can't alias. That pre-blur also softened the sharp end,
  which showed as a faint line where the bar ends. The desktop shader keeps taps at most 2 px
  apart (up to 48 a side) and only pre-blurs past 32 px of sigma per band, so the sharp end stays
  exactly sharp.

## AGSL shaders

`agsl.rs` turns AGSL into Vulkan-style GLSL 450 the way the phone's GLES fallback
(`AgslTranspiler.kt`) does. naga then parses it, and `runtime.rs` reads the uniform block naga laid
out, so uniforms are set by name with no guessing about std140 padding. The phone's
`AmbientBackdrop` shader is in `native/src/shaders/ambient.agsl` word for word, and a test checks
it compiles.

What a shader sees:

- `main(float2 p)` gets pixel coordinates (physical pixels, like Android). For a layer effect,
  `(0, 0)` is the layer's top-left. For paint it's the rect's top-left.
- `content.eval(p)` reads the layer in those same coordinates and returns transparent outside it.
  Any other `uniform shader` input is bound with `ShaderEffect::image` and read in its own
  pixels.
- `layout(color)` uniforms are passed straight (not premultiplied), as Skia does.
- Uniforms the shader doesn't declare are skipped, so a module shader can ignore values it doesn't
  use.
- Compile errors come back as readable text with line numbers, never a crash.

## The UI toolkit (`native/src/ui`)

Every frame rebuilds a tree of `El` boxes, lays it out with taffy, and paints it into the scene.
The builder methods are named after the CSS they stand for (`pad`, `gap`, `radius`, `absolute`,
`glass`, `shadow`), so a rule in `styles.css` ports over line for line.

- **Hover and clicks** are resolved against the previous frame's boxes, in paint order, so
  whatever was drawn on top wins. Elements ask `ui.hovered(id)`, `ui.pressed(id)` and
  `ui.clicked(id)`.
- **Animation** uses `ui.anim(id, target, seconds, curve)`. A new target starts from wherever the
  value is, so interrupted transitions never jump. `Curve::Ios` is the webview's `--ease-ios`.
- **Scrolling:** `scroll_y(id)` makes a box scroll, and the wheel goes to whichever scroll view is
  under the pointer.
- **Layers:** `.layer(Layer)` draws a box into its own layer, which gives element blur, glow, or an
  AGSL effect on that box.
- **Icons** are the webview's SVGs, copied byte for byte from `ui/js/app.js` into
  `native/assets/icons/`. resvg rasterises them into the glyph atlas, so they tint and batch like
  text.
- **Text** wraps to its box, as CSS text does. `.lines(1)` keeps a label on one line with an
  ellipsis. Letter spacing defaults to the webview's `-0.04em`.

Two taffy 0.16 traps, both of which looked like rendering bugs:

- **The measure callback is the whole leaf layout.** It has to call `compute_leaf_layout` itself.
  Returning a size directly dropped every fixed-size image and icon to zero.
- **Boxes default to `position: static`.** An absolute child then sizes against a distant
  ancestor. `div()` sets `position: relative`, which every box in the webview effectively is.

## The shell (`native/src/shell`)

These are the webview shell's numbers, from `styles.css`:

- **Rail:** x 10, width 52, glass, radius 20. It grows from its top edge when opened. The page's
  left edge moves from 52 to 88 as the rail opens.
- **Pill:** 46 tall, 24 from the top, glass. It holds the song chip, transport, modes and pane
  buttons, with a progress line along its bottom edge.
- **Right pane:** 340 wide, 296 at 1120 px and narrower. At 860 px and narrower it slides over the
  page with a scrim instead.
- **Corner nav:** starts 36 from the top on the mac, under the traffic lights.

Clicks and shortcuts work: ⌘1, ⌘3, ⌘F, ⌘⌥B, ⌘L and Space. The top 44 px drag the window wherever
nothing clickable sits.

## The full player and the album and playlist page

Both follow the desktop mockups, with the phone's landscape player (`FlagshipLandscape.kt`) for the
details.

- **Full player** (`shell/player.rs`): grows out of the pill. Its clip rounds out mid-flight and
  lands square, and the content scales with it. The background is the phone's
  `CoverGradientBackdrop`: a 48 px soft cover warped by `shaders/warp.agsl` at half resolution,
  under a 22% shade. The cover sits down the left and dissolves into the wash through a masked
  layer plus a progressive band. The band fades out past the cover's edge, so nothing it smears
  stops in a line.
- **Shades:** the lyrics side gets the landscape player's 22% panel shade. A white cover adds its
  glare guard, up to 26% more there and up to 30% under the title. `images.rs` measures glare the
  way `AmbientColors.kt` does: the share of the bottom 40% that's near white.
- **Queue** (`shell/queue.rs`): takes the lyrics' place, crossfading.
- **Song menu & player sheets** (`shell/sheet.rs`): every player menu and sheet (`•••`, tapping the
  song title/artist, song details, about song, stream info, sleep timer, add to playlist, and right
  click menus) shares one anchored popover panel (`sheet::panel`, `#232323` card with grouped
  `#333333` tiles, no mobile grabber). It rises directly on top of (or under) the button or text
  that opened it (`sheet::place`), and sub-pages swap in place inside the same panel with a back
  arrow instead of creating a new sheet.
- **Album and playlist page** (`pages/collection.rs`): the cover on the left dissolves into
  `CoverThemeColor`, the dominant colour of the cover's foot, pushed dark. On the right is a
  desktop list: 40 px covers, and artist and time columns that line up with the header. It has the
  phone's Play pill and round shuffle.
- **Covers** (`pages/artwork.rs`): the phone's rules. Artists are round. A playlist with no cover of
  its own gets a 2×2 grid of its first songs. The generated styles and the Liked cover are drawn
  live. A picked or generated cover needs somewhere to be stored first, because `LocalPlaylist` in
  core has no cover field.
- **Home order** (`pages/sections.rs`): the phone's section order, ready to use. It needs the
  library (recently played, most played, pinned) before it can do more than tidy YouTube's shelves.
- **Video stills:** an `i.ytimg` cover drawn wider than 480 px asks for `maxresdefault`, and falls
  back to `hqdefault` when a video has no big still. The black bars of the 4:3 stills are trimmed
  before cropping.

Snapshots: `--full`, `--full-at 0.5` (the slide pinned partway), `--queue`, `--menu` and `--open`.

## Lyrics (`shell/lyrics.rs`)

This is the phone's `LyricsGlowLine`, `LyricsScreen` and `LyricsStagger`, shared by the pane and
the full player.

- **Sung line:** drawn a glyph at a time through `Scene::text_glyphs`. The text is laid out once, and
  each glyph knows its byte, its wrapped line and its advance.
  - The sweep is a gradient on the glyph quads themselves (`KIND_GLYPH_SWEEP`), so it needs no
    layer. Brightness falls linearly through a soft edge that spans 0.6 letters either side of the
    head.
  - Letters still to be sung wait 0.09 em low. They rise as a whole word and letter by letter at
    once (55% of the rise is the letter's own).
  - A word held 1 s or longer swells by 7.5% and lifts, spreading from its middle.
  - What's been sung glows white in one glow layer, and the glow is stronger while a note is held.
  - Lyrics with only line timing light the whole line and lift it into place.
- **The other lines:** they ease between looks over 0.6 s: next line 50%, past lines 24%, the rest
  38%, with blur growing by distance. Lines more than two from the sung one share one blur layer
  per side, so a long song costs at most two extra layers.
- **Following the song:** the recenter takes 950 ms on cubic-bezier(0.42, 0, 0.16, 1).
  - Rows below the sung line hold back by however far the list just moved, then catch up on
    critically damped springs, 55 ms slower per row.
  - Seeks and the first placement land straight away.
  - The old follow nudged the target by a distance it measured mid-glide, which counted the same
    distance again every frame. That was the shaking.
- **Clock:** `Shell::tick_clock` runs the playhead on the frame clock and leans 8% a frame toward
  the audio's own position, so the sweep doesn't step with each audio buffer.
- **Gaps:** a gap of 4 s or more between lines (or before the first one) opens three dots that
  fill as it passes.
- **Providers:** all 14 of the phone's, in its order. Unison and lrc.red are new in core.
- **Testing:** `--seek <seconds>` and `--fake-words` (which makes up word timing for line-timed
  lyrics) let a snapshot show the sweep on any song.

## The hero

- Covers are fetched once at 1280×720 and cropped while drawing (`cover_fit`). A hero that changes
  width (the pane sliding in) no longer stretches or refetches, which is what was turning it black.
- The soft bottom and the scroll-away softening are a small blurred copy (`Images::haze`, 192×108
  blurred once) faded over the cover with ramped image quads (`KIND_IMAGE_RAMP`), not live blurs.
- A slide between two covers fades the incoming one in through a ramp on its own quads, with the
  scrim drawn once over both. That's no blur and no layer, where it used to be two radius-32 blurs
  and a full-hero layer every frame. The gacha card keeps the layer path.

## Input

- Right click, two-finger click and ctrl-click land on `Ui::context_clicked`.
- The mouse's back button, and a two-finger swipe right that no shelf could scroll, land on
  `Ui::went_back`. Both step back like Escape: the song menu, then the queue, then the player, then
  the page.

## Real data (`backend.rs`, `images.rs`, `pages/`)

- **Backend thread.** The core crate runs on a tokio thread of its own. The UI sends requests (home
  feed, a cover, a song's lyrics) and picks up the answers at the start of each frame, so a frame
  never waits on the network. When an answer lands, winit's event loop proxy wakes the window.
- **Covers.** They're fetched at the size they're drawn: YouTube scales its own covers by URL.
  They're centre-cropped like CSS `object-fit: cover`, decoded off the main thread, and uploaded as
  textures. A cover nobody draws for 1800 frames is let go. Each cover's 4×4 colour grid feeds
  the ambient backdrop.
- **Home.** `shelves.rs` ports `shelves.js`: videos as wide cards, three or more songs as the
  three-row track grid, playlists as tall collection cards, the rest as cover cards. The greeting
  uses the same first name as the webview's hero.
- **Lyrics.** They come from the core crate's providers in their default order. The native app
  doesn't open your library files yet, since the webview app uses them too.

Still to come:

- Clicking a song "picks" it: the pill, backdrop and pane follow it, but there's no sound until
  audio is ported. Until then the progress line stays at the start and the first lyric line is
  the sung one.
- The rail shows only Liked and New, because your playlists come from the library.
- Every cover on the home page is requested at once, with no lazy loading yet.

## Version 1.0: playback, pages and the rest

### Playback (`audio/`, `shell/playback.rs`)

- **Gapless and crossfade.** The next song's stream is asked for 30 s (plus the fade) before the end and
  handed to the player with `queue_next`. The decoder fades the two on equal-power curves, or joins them
  with no gap, and marks the output frame where the new song starts (`switch_at`). The speaker counts
  frames and raises `switched` when it gets there, so the ui moves on exactly when the sound does.
- **Loudness evening** is applied per song by the decoder now, so two songs can overlap at their own levels.
- **Autoplay** keeps three songs waiting: it pages through the radio's continuation, or starts a radio from
  the queue's last song, and gives up after three answers that bring nothing new.
- **When a song won't play** the popup (`shell/alert.rs`) says so and, unless "Don't skip on failure" is on,
  the next song starts. A song that hasn't moved for the skip timeout counts as failed.
- **Dropped links.** A download that fails asks YouTube for a fresh link and carries on from the same byte
  (up to three times), and a server that ignores the range has the repeated bytes skipped.
- **Output changes.** A lost device, or a new default output (headphones plugged in), rebuilds the output
  and decoder with a fresh shared block and seeks back to where it was.
- **Hidden window.** A covered or minimised window draws nothing, so playback's upkeep (`Shell::background`)
  runs on a 250 ms timer from `about_to_wait`. On the mac an `NSProcessInfo` activity stops App Nap while
  music plays. This was the "song stopped until I opened the app" bug.

### Pages

- **Search** (`pages/search.rs`): history and the moods and genres cards when empty; typing searches after
  0.45 s, with filter chips, a top result and the history on the right. A category opens in place.
- **Artist** (`pages/artist.rs`): a layer between the tab and album pages. Apple Music's motion banner
  (`canvas::lookup_artist_editorial`) plays at 960x540 when it's found, over its still or YouTube's banner.
- **Library** (`pages/library.rs`): chips, the month's stats card, the TV's category cards, pinned
  playlists, a new playlist tile, and the liked and history lists.
- **Song menu everywhere**: pages hand a right-clicked song back through `Covers::menu`. Add to a playlist
  turns the menu into a picker in place.

### Settings and the rest

- **Integrations** (`shell/integrations.rs`, `core/src/integrations`): Discord through the desktop app's
  local socket (needs an application id, built in from `DISCORD_CLIENT_ID` or typed in), Last.fm (web
  sign-in, MD5-signed calls) and ListenBrainz (token). A scrobble goes out at half the song or 4 minutes.
- **Modules** (`core/src/modules.rs`): the phone's web modules. Songs come from a module before YouTube,
  lyrics before the built-in sources. Looks are turned away, since the desktop has none of the phone's.
- **Profiles** (`core/src/profiles.rs`, `shell/profiles.rs`): each profile has its own data folder, with the
  first one where the data always was. Passcodes are PBKDF2 hashes with the phone's growing wait.
  Switching restarts the app.
- **Updates** (`core/src/updater.rs`): GitHub releases, matched by the asset name's platform word
  (`windows-x64`, `macos-arm64`, `macos-universal`, `linux-x64`), swapped in once the app closes.
- **Window**: Windows and Linux have no title bar. `shell/window_controls.rs` draws the three buttons and
  `main.rs` resizes from the edges.
- **Canvas**: `ffmpeg` is looked for beside the app, on the path and where installers put it, since an app
  opened from the Finder doesn't see the shell's path. A canvas no screen shows stops decoding. A 64 px
  blurred copy of each frame drives the full player's background.
- **Sync**: plays are journalled when they end, with the time really heard. A computer's playlists go to
  the phone in `/changes` and come back filtered out, so they never show up twice.

## Measured

On a 2017 MacBook Pro (Radeon Pro 555, Metal), the demo with every effect on, release build:

- 2560×1640: 13.9 ms a frame, 3.5 ms of it CPU and about 10.5 ms GPU,
- 1280×820: 7.7 ms a frame.

`--bench` waits on the GPU every frame, so these numbers are pessimistic. A real window keeps two
frames in flight, so CPU and GPU overlap. The release binary is 5.3 MB.

Two changes cut the GPU time. The ambient shader runs at half size (the webview and phone do the
same). The progressive taps went from 1.25 px to 2 px apart.

The pass scheduler made no measurable difference on this AMD GPU, which draws straight to memory.
It's there for Apple Silicon, where every reopened full-screen pass costs a load and store of the
whole frame. That hasn't been measured yet.

## Not there yet

- Progressive glass clips to a plain rectangle. Rounded corners only apply to Gaussian glass.
- Layers move and scale but don't rotate.
- When the glyph atlas fills, it starts over. Glyphs placed earlier that frame draw wrong for one
  frame.
- Glass inside a layer reads that layer's own content, not the whole frame. That matches Android,
  but it's worth knowing.
- Glass and shader fills now respect the clip they were drawn under, but glass only takes its
  rectangle. A rounded clip's corners don't cut glass.

## Port plan

Each step is a separate piece of work.

1. **Share the backend.** Done. `core/` holds `youtube`, `lyrics`, `library`, `link`, `local` and
   `palette.rs`. The link's Tauri `AppHandle` became an event callback passed to `start()`, along
   with the app version it reports to the phone. `native/` uses it through `backend.rs`. Its tests
   share native's build folder to save disk: `cd core && CARGO_TARGET_DIR=../native/target cargo test`.
2. **UI foundation.** Done: layout, hit testing, pointer input, scroll views, animation, icons and
   the shell. Still to do: keyboard focus, a text field (IME for Japanese and Korean input is the
   hard part), horizontal shelf scrolling, and `transport.js`'s spring glyph morphs.
3. **Audio.** The webview plays through `<audio>` and runs the EQ in WebAudio (`audiofx.js`). Native
   needs decoding (`symphonia` for AAC/M4A and FLAC, plus an Opus decoder for YouTube's WebM
   streams), output (`cpal`), and the EQ ported to biquads.
4. **Screens**, in the order people use them. Home shelves, the pill and lyrics are in, on real
   data. Next: the full player, the hero carousel, album, artist and playlist pages, library,
   search, then settings and devices.
5. **Window chrome.** macOS keeps its traffic lights. Windows and Linux get the custom top-right
   controls. `menu.rs` carries over.
6. **Switch over** once the native app matches the webview screen for screen.
