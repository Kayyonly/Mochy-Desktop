<div align="center">

  <img src="native/assets/app-icons/icon.png" width="128" height="128" alt="Mochy icon"/>

  <h1>Mochy Desktop</h1>

  <sub>What is Mochy Desktop? its Mochy Music but on ur computer! a sleek modern music player for mac, windows and linux, drawn straight on the gpu, open source and doesn’t collect ur data >_< !! oh and, still in alpha! so please expect some bug :)</sub>
  <br/><br/>

<p align="center">
  <a href="https://github.com/ryukeicii/Mochy-Desktop/releases">
    <img src="https://shieldcn.dev/github/downloads/ryukeicii/Mochy-Desktop.svg?mode=dark&radius=999&font=geist&split=true&height=28&fontSize=13&labelColor=1e1e2e&labelTextColor=ffffff&color=313244&valueColor=ffffff&logoColor=fab387" alt="Downloads">
  </a>
  <a href="https://github.com/ryukeicii/Mochy-Desktop/stargazers">
    <img src="https://shieldcn.dev/github/stars/ryukeicii/Mochy-Desktop.svg?mode=dark&radius=999&font=geist&split=true&height=28&fontSize=13&labelColor=1e1e2e&labelTextColor=ffffff&color=313244&valueColor=ffffff&logoColor=f9e2af" alt="Stars">
  </a>
  <a href="https://github.com/ryukeicii/Mochy-Desktop/releases/latest">
    <img src="https://shieldcn.dev/github/release/ryukeicii/Mochy-Desktop.svg?mode=dark&radius=999&font=geist&split=true&height=28&fontSize=13&labelColor=1e1e2e&labelTextColor=ffffff&color=313244&valueColor=ffffff&logoColor=cba6f7" alt="Release">
  </a>
  <a href="#hhhh-how-to-install-3">
    <img src="https://shieldcn.dev/badge/Desktop-macOS%20%C2%B7%20Windows%20%C2%B7%20Linux-313244.svg?mode=dark&radius=999&font=geist&split=true&height=28&fontSize=13&labelColor=1e1e2e&labelTextColor=ffffff&color=313244&valueColor=ffffff&logoColor=94e2d5" alt="macOS, Windows and Linux">
  </a>
  <a href="https://github.com/realidkroo/mochy-music">
    <img src="https://shieldcn.dev/badge/Android-Get%20the%20app-313244.svg?mode=dark&radius=999&font=geist&split=true&height=28&fontSize=13&labelColor=1e1e2e&labelTextColor=ffffff&color=313244&valueColor=ffffff&logo=android&logoColor=a6e3a1" alt="Mochy for Android">
  </a>
  <a href="https://discord.gg/4DAafDMxZb">
    <img src="https://shieldcn.dev/badge/Discord-Join%20Server-313244.svg?mode=dark&radius=999&font=geist&split=true&height=28&fontSize=13&labelColor=1e1e2e&labelTextColor=ffffff&color=313244&valueColor=ffffff&logo=discord&logoColor=b4befe" alt="Mochy's Bar">
  </a>
</p>
</div>


# Mochy Desktop, a free and open source music player for your computer

Mochy Desktop is the computer version of [Mochy Music](https://github.com/realidkroo/mochy-music). It plays from YouTube Music and from modules, shows word by word lyrics, has an audio lab, pairs with your phone, and is written in Rust and drawn straight on the GPU, so it stays light and smooth. No account needed, no ads, no tracking.

> [!WARNING]
> Mochy Desktop is still in alpha, expect some bugs! Reporting them helps a lot.

---

## Features

| Area | What you get |
|---|---|
| **Player** | A full screen player with the cover melting into a moving colour wash, Apple Music animated covers, gapless playback or crossfade, and a queue with shuffle, repeat and endless autoplay. |
| **Lyrics** | Word by word, asked from many sources and the best one kept. Backing vocals, duets, a glow on held notes, click a line to jump to it. Japanese, Chinese, Korean and Cyrillic lyrics get readings under them. |
| **Audio lab** | An equalizer with AutoEq headphone profiles, and loudness evening so every song plays at a similar volume. |
| **Library** | Likes, playlists, your local music folders, listening stats and a card for this month. Import a Mochy backup to bring everything over. |
| **Mochy Link** | Pair with Mochy on your phone over wi-fi. Your libraries stay in sync, you can control one from the other, and each can play the other's song files (flac too). |
| **Profiles** | Everyone on the computer gets their own library and settings, with an optional passcode. |
| **Modules** | Add songs, lyrics and song info from the same web modules the phone uses. |
| **Integrations** | Discord status, Last.fm and ListenBrainz scrobbling. |
| **Privacy** | No account system, no server of ours, no analytics. Read the code, it's all here. |

---

## Hhhh-how to install? :3

1. Open the [latest release](https://github.com/ryukeicii/Mochy-Desktop/releases/latest).
2. Download the file for your computer from the table below.
3. Open it and you're in. Mochy checks for new versions by itself and updates in place.

| Your computer | Download |
|---|---|
| **Windows 10 or 11** | `Mochy-<version>-win64.exe`, or `Mochy-<version>-windows-x64.zip` if you'd rather unzip it |
| **Old 32-bit Windows** | `Mochy-<version>-win32.exe` or `Mochy-<version>-windows-x86.zip` |
| **Mac with Apple Silicon (M1 and newer)** | `Mochy-<version>-arm64.dmg` |
| **Intel Mac** | `Mochy-<version>-x86_64.dmg`, or `Mochy-<version>-universal.dmg` which runs on both |
| **Debian, Ubuntu, Mint, Pop!_OS** | `mochy_<version>_amd64.deb` |
| **Fedora, Nobara** | `mochy-<version>-1.x86_64.rpm` |
| **Arch, EndeavourOS, Manjaro, CachyOS** | `mochy-<version>-1-x86_64.pkg.tar.zst` |
| **Any other Linux (x64)** | `Mochy-<version>-linux-x64.tar.gz` |
| **Linux on ARM** | Build it yourself, see [How to build it yourself](#how-to-build-it-yourself) |

On a Mac, open the `.dmg` and drag Mochy into Applications. On Linux, install the `.deb`, `.rpm`, or `.pkg.tar.zst` with your package manager (or unpack the `.tar.gz` into `~/.local/bin`). The Linux packages don't update themselves, so grab the new one the same way when there's an update.

> [!TIP]
> Only download Mochy from the releases page of this repo. A random link somewhere else could be a modified app, and then your logins would not be safe, pls avoid those.

### Animated covers need ffmpeg

Animated album covers are decoded by `ffmpeg`. Without it, covers stay still and everything else works fine.

| System | Command |
|---|---|
| macOS | `brew install ffmpeg` |
| Windows | `winget install ffmpeg` |
| Linux | Your distro's `ffmpeg` package, like `sudo apt install ffmpeg` |

---

## Where the code lives

| Path | What is in it |
|---|---|
| `native` | The app itself. Opens the window, draws everything on the GPU with wgpu, and plays the audio. |
| `native/src/gfx` | The drawing engine. Layers, glass, blur, glow and Android style AGSL shaders. |
| `native/src/ui` | The UI toolkit. Flexbox layout, input, scrolling, animation and icons. |
| `native/src/shell`, `native/src/pages` | What you see. The player, lyrics, settings, home, search, library, album and artist pages. |
| `native/src/audio` | Playback. Decoding, the equalizer, gapless and crossfade, and the sound output. |
| `core` | Everything that isn't drawing. YouTube Music, lyrics, the library, Mochy Link, local files, modules, profiles, updates, Discord and scrobbling. |
| `scripts` | Build and packaging scripts for Linux, macOS and releases. |

---

# FAQ

**Q: Do I need the phone app?**

A: Nope, Mochy Desktop works on its own. If you do have Mochy on your phone, pair them in Settings → Device integration and they keep each other in sync.

**Q: My Mac says Mochy can't be opened because it can't check it for malware**

A: Mochy isn't notarized by Apple (that costs money every year). Open System Settings → Privacy & Security, scroll down and press **Open Anyway** next to Mochy. You only do this once.

**Q: Windows says it protected my PC**

A: Same thing, the app isn't signed with a paid certificate. Press **More info**, then **Run anyway**.

**Q: Covers don't move**

A: Install ffmpeg, see [Animated covers need ffmpeg](#animated-covers-need-ffmpeg). Data saver keeps them still too.

**Q: The window doesn't open on Linux**

A: Mochy draws with Vulkan, so your graphics driver needs Vulkan support (`mesa-vulkan-drivers` / `vulkan-radeon` / `vulkan-intel`, or the proprietary NVIDIA driver). If Wayland misbehaves on your compositor, try `WAYLAND_DISPLAY= mochy` to compare under XWayland.

**Q: Where's my data?**

A: All on your computer. On Linux it's `~/.local/share/Mochy`, and nothing is sent to a server of ours, because there isn't one.

**Q: Can I contribute?**

A: Ofc! See [Contributing](#contributing).

---

## How to build it yourself

You only need this if you want to change the code or you're on a system without a download (like Linux on ARM).

### What you need

- [Rust](https://rustup.rs), the latest stable
- About 10 GB free disk space, the first build downloads a lottt
- Internet for the first build
- **Mac:** Apple's command line tools (`xcode-select --install`)
- **Windows:** [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with **Desktop development with C++** ticked
- **Linux:** the build packages for your distro, see below

### Steps

```bash
git clone https://github.com/ryukeicii/Mochy-Desktop.git
cd Mochy-Desktop/native
cargo run --release
```

First build takes a while, the next ones are much faster. The app lands in `native/target/release/mochy-native` (`mochy-native.exe` on Windows).

### Building on Linux

Install the build packages for your distro first.

**Debian, Ubuntu, Linux Mint, Pop!_OS**

```bash
sudo apt update && sudo apt install -y \
  build-essential pkg-config \
  libasound2-dev libfontconfig1-dev libxkbcommon-dev libwayland-dev \
  libx11-dev libxcursor-dev libxrandr-dev libxi-dev libvulkan-dev
```

**Fedora, Nobara and other RHEL-based distros**

```bash
sudo dnf install -y \
  gcc gcc-c++ make pkgconf-pkg-config \
  alsa-lib-devel fontconfig-devel libxkbcommon-devel wayland-devel \
  libX11-devel libXcursor-devel libXrandr-devel libXi-devel vulkan-loader-devel
```

**Arch, EndeavourOS, Manjaro, CachyOS**

```bash
sudo pacman -S --needed \
  base-devel pkgconf \
  alsa-lib fontconfig libxkbcommon wayland \
  libx11 libxcursor libxrandr libxi vulkan-icd-loader vulkan-headers
```

**openSUSE Tumbleweed and Leap**

```bash
sudo zypper install -y \
  gcc gcc-c++ make pkg-config \
  alsa-devel fontconfig-devel libxkbcommon-devel wayland-devel \
  libX11-devel libXcursor-devel libXrandr-devel libXi-devel vulkan-devel
```

Then build it, or let the helper script install the packages, build Mochy and add it to your app launcher in one go:

```bash
cargo build --release --manifest-path native/Cargo.toml   # build only
./scripts/build-linux.sh --deps --install                 # or everything at once
```

### Optional keys

Mochy builds fine without these, people then type their own under Settings → Integrations. To bake them in, set them in your terminal before building (or as repository secrets for the GitHub workflow):

```bash
export LASTFM_API_KEY=...
export LASTFM_SECRET=...
export DISCORD_CLIENT_ID=...
```

Never commit your keys.

### Check your change

```bash
cd native
cargo check    # does it compile?
cargo test     # engine, toolkit and layout tests
```

Use `cargo run` (a dev build) while you're playing around, it compiles much much faster. Judge smoothness on a `--release` build.

---

## Contributing

Want to send a fix? The short version:

1. Fork, make a short branch, keep one fix or feature per pull request.
2. Match the code around you. Comments are one short lowercase line that says why, not what.
3. Don't trade a feature or animation for speed. Show before/after screenshots for UI changes.
4. Test it on your system, then open the pull request.

> [!NOTE]
> AI written code is fine, blind AI slop is not. Read it, run it and understand it before you send it.

Found a bug? Report it on [issues](https://github.com/ryukeicii/Mochy-Desktop/issues) with your Mochy version, your system (macOS, Windows or which Linux distro), and what happened. Running Mochy from a terminal prints what went wrong, so paste that too, plus a screenshot if you can.

---

## Disclaimer

Mochy is an independent, unofficial project made for personal and educational use. It is provided as is, without warranty of any kind.

- Mochy is fully open source and made purely for educational and personal use. That's why we don't sell or monetize it, and we have no plans to. Thanks!
- We deeply respect the hard work of artists, musicians and content creators. Without them there is no Mochy either. Please subscribe to Apple Music or YouTube Premium to support the creators you listen to.
- It is **not affiliated with, endorsed by, or sponsored by** YouTube, YouTube Music, Google, Apple, Last.fm, ListenBrainz, Discord or any other service it can connect to. All names, logos and brands belong to their respective owners.
- Mochy does not host, store or distribute any music. Everything is fetched from third-party services when you ask for it, and those services can change or stop working at any time.
- You are responsible for how you use the app, including the terms of service of the accounts and services you connect and the copyright laws where you live.

---

## Forking Mochy

Forks are welcome, that's what open source is for! Just two asks:

- **Keep the credit.** If you rename it, please keep the credits of this app and of the projects that made Mochy possible.
- **Keep it free.** Mochy is not monetized and never will be. Please don't put features behind a paywall. A donation page is fine.

---

## These incredible projects helped mochy a lot! check them out too :3

- **[Mochy Music](https://github.com/realidkroo/mochy-music)**, the Android app this one comes from. The design, the transport animations and the Mochy Link protocol all started there.
- **[AutoEq](https://github.com/jaakkopasanen/AutoEq)** ([Web](https://autoeq.app)), the headphone equalizer profiles.
- **[Inter](https://github.com/rsms/inter)** by [rsms](https://github.com/rsms), the typeface.
- **[wgpu](https://github.com/gfx-rs/wgpu)**, drawing on Metal, DirectX 12 and Vulkan from one codebase.
- **[winit](https://github.com/rust-windowing/winit)**, the window and input.
- **[cosmic-text](https://github.com/pop-os/cosmic-text)**, text shaping and font fallback.
- **[taffy](https://github.com/DioxusLabs/taffy)**, flexbox and grid layout.
- **[Symphonia](https://github.com/pdeljanov/Symphonia)** and **[cpal](https://github.com/RustAudio/cpal)**, decoding and playing the audio.
- **[resvg](https://github.com/linebender/resvg)**, the icons.
- **[Lindera](https://github.com/lindera/lindera)**, Japanese lyric readings.
- **[Tokio](https://github.com/tokio-rs/tokio)** and **[reqwest](https://github.com/seanmonstar/reqwest)**, talking to YouTube Music, the lyrics sites and everything else.
- **[lofty](https://github.com/Serial-ATA/lofty-rs)**, reading tags and artwork from your local files.
- **[rusqlite](https://github.com/rusqlite/rusqlite)**, reading the phone's library when it syncs.
- **[mdns-sd](https://github.com/keepsimple1/mdns-sd)** and **[ring](https://github.com/briansmith/ring)**, finding your phone on the wi-fi and pairing with it safely.

---

## Open source APIs mochy talks to!!

These are the open source APIs mochy gets its lyrics from. They r free for everyone because of these good people, so go give them a star!

- **Better Lyrics API** by [Boidushya](https://github.com/boidushya) ([repos](https://github.com/better-lyrics/api))
- **LyricsPlus** by [Ibra Al Tabian](https://github.com/ibratabian17) ([repos](https://github.com/ibratabian17/LyricsPlus))
- **SimpMusic Lyrics** by [maxrave-dev](https://github.com/maxrave-dev) ([repos](https://github.com/maxrave-dev/SimpMusic))
- **LRCLIB** by [tranxuanthang](https://github.com/tranxuanthang) ([repos](https://github.com/tranxuanthang/lrclib) / [Website](https://lrclib.net/))
- **Unison Lyrics** ([repos](https://github.com/better-lyrics/unison))
- **lrc.red** ([Web](https://lrc.red)), word timed lyrics for millions of songs, free for everyone

---

<div align="center">
  <sub>star the repo plssss apreciate it!!!!!</sub>
</div>
