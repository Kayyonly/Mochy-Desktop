# Building Mochy Desktop

This guide is for building Mochy from its source code, on a Mac, on Windows or on any Linux distro. If you only want to use the app, grab a download from the [releases page](https://github.com/ryukeicii/Mochy-Desktop/releases) instead. It's much quicker.

Mochy is two Rust crates. `native/` is the app itself (the window, the GPU drawing, the pages and the audio). `core/` is everything that isn't drawing (YouTube Music, lyrics, the library, Mochy Link, local files, modules and updates). `native/` pulls `core/` in by itself, so you always build from `native/`.

---

## What every computer needs

- **Rust**, the latest stable version, from [rustup.rs](https://rustup.rs).
- **About 10 GB of free disk space.** The build folder `native/target` grows to several GB.
- **Internet for the first build.** Cargo downloads every crate, and the Japanese dictionary used for lyric readings is downloaded and baked into the app.
- **A graphics driver Mochy can draw with.** Metal on a Mac, DirectX 12 or Vulkan on Windows, Vulkan on Linux.

The first build takes a while, often 10 to 30 minutes. Later builds only redo what changed and are much faster.

Then follow the part for your system.

---

## macOS

1. Install Apple's command line tools, if you don't have them yet:

   ```bash
   xcode-select --install
   ```

2. Install Rust:

   ```bash
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   ```

3. Get the code, then build and open Mochy:

   ```bash
   git clone https://github.com/ryukeicii/Mochy-Desktop.git
   cd Mochy-Desktop/native
   cargo run --release
   ```

The program lands in `native/target/release/mochy-native`.

### Turning it into Mochy.app

`scripts/package-macos.sh` wraps a built program in a `Mochy.app` with its icon, signs it ad hoc so macOS will open it, and zips it. It takes the program, the version, the output folder and a name for the build:

```bash
./scripts/package-macos.sh native/target/release/mochy-native 1.0.0 dist mine
```

### Apple Silicon, Intel and universal builds

A Mac builds for its own chip by default. To build for both and glue them together into one universal app:

```bash
rustup target add aarch64-apple-darwin x86_64-apple-darwin

cd native
cargo build --release --target aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin
cd ..

mkdir -p dist/universal
lipo -create \
  native/target/aarch64-apple-darwin/release/mochy-native \
  native/target/x86_64-apple-darwin/release/mochy-native \
  -output dist/universal/mochy-native

./scripts/package-macos.sh dist/universal/mochy-native 1.0.0 dist universal
```

---

## Windows

1. Install the [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) and tick **Desktop development with C++** in the installer. That brings the MSVC compiler and the Windows SDK, which Rust needs to link the app and give the exe its icon.
2. Install Rust from [rustup.rs](https://rustup.rs) and keep the default MSVC toolchain it offers.
3. Get the code and build it in PowerShell:

   ```powershell
   git clone https://github.com/ryukeicii/Mochy-Desktop.git
   cd Mochy-Desktop\native
   cargo build --release
   ```

The app is `native\target\release\mochy-native.exe`. Rename it to `Mochy.exe` if you like, it doesn't need anything else next to it.

For older 32-bit Windows, add the 32-bit target and build for it:

```powershell
rustup target add i686-pc-windows-msvc
cargo build --release --target i686-pc-windows-msvc
```

That one lands in `native\target\i686-pc-windows-msvc\release\mochy-native.exe`.

---

## Linux

Mochy builds on `x86_64` and `aarch64` (a Raspberry Pi 5, an Asahi Mac, an ARM laptop) and runs under both Wayland and X11. To run it you also need a Vulkan driver, and the [Linux guide](linux.md) covers that plus sound and file pickers.

### 1. Install Rust

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

### 2. Install the build packages for your distro

**Debian, Ubuntu, Linux Mint, Pop!_OS, Zorin, elementary**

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

**Arch, EndeavourOS, Manjaro, CachyOS, Garuda**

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

**Any other distro.** Look for your distro's versions of these and install them. The names are usually close to the ones above.

| You need | Why |
|---|---|
| A C compiler, `make` and `pkg-config` | A few crates build small bits of C |
| ALSA development files | Sound output |
| fontconfig | Finding your system fonts |
| libxkbcommon, Wayland and X11 (libX11, libXcursor, libXrandr, libXi) | The window and the keyboard |
| The Vulkan loader | Drawing on the GPU |

### 3. Build and run

```bash
git clone https://github.com/ryukeicii/Mochy-Desktop.git
cd Mochy-Desktop
cargo build --release --manifest-path native/Cargo.toml
./native/target/release/mochy-native
```

### Or let the script do all of it

`scripts/build-linux.sh` can install the packages, build Mochy and add it to your app launcher in one go:

```bash
chmod +x scripts/build-linux.sh
./scripts/build-linux.sh --deps --install
```

| Option | What it does |
|---|---|
| `--deps` | Installs the build packages with apt, dnf, pacman or zypper |
| `--install` | Puts `mochy` in `~/.local/bin`, plus its icon and a launcher entry |
| neither | Only builds `native/target/release/mochy-native` |

To update later, pull the new code and run the script again:

```bash
git pull
./scripts/build-linux.sh --install
```

---

## Last.fm and Discord keys (optional)

Mochy builds fine without these. Without them, people type their own keys under Settings → Integrations. To bake them into your build instead, set them in the same terminal before you build:

```bash
export LASTFM_API_KEY=...
export LASTFM_SECRET=...
export DISCORD_CLIENT_ID=...
```

In PowerShell it's `$env:LASTFM_API_KEY = "..."` and so on. Never commit your keys.

---

## While you work on it

Run these from `native/`.

| Command | What it does |
|---|---|
| `cargo check` | The quickest way to see if it compiles |
| `cargo run` | A dev build, much faster to compile and still smooth enough to use |
| `cargo run --release` | The real thing. Judge smoothness on this one |
| `cargo test` | Engine, toolkit and layout tests |
| `cargo run -- --snapshot out.png --scale 2` | Renders one frame to a png without opening a window |
| `cargo run -- --bench 150 --scale 2` | Times 150 frames, CPU and GPU together |

`--snapshot` takes the app's state too (`--sidebar`, `--pane lyrics`, `--full`, `--tab` and more). [docs/notes/native.md](notes/native.md) lists them all.

The core crate's tests can share native's build folder, so they don't download and build everything a second time:

```bash
cd core
CARGO_TARGET_DIR=../native/target cargo test
```

---

## Making a release

**On GitHub.** Push a tag that starts with `v`, like `v1.0.1`. The release workflow builds Windows x64 and x86, macOS Apple Silicon, Intel and universal, and Linux x64 as a tarball plus a `.deb`, an `.rpm` and an Arch package. Each package is installed on a clean Debian, Ubuntu, Fedora and Arch first, and only when all of that passes are the files attached to a GitHub release. The package recipe is `scripts/nfpm.yaml`. It also builds an arm64 Android APK, Mochy Native, which installs beside the Kotlin app instead of over it. The keys come from the repository secrets `LASTFM_API_KEY`, `LASTFM_SECRET` and `DISCORD_CLIENT_ID`, and the APK's signing key from `ANDROID_KEYSTORE_BASE64`. Without that one the APK gets a throwaway key, and phones have to uninstall the old one before it installs.

**The Android APK on its own.** `scripts/build-android.sh --release` builds it into `dist/` with the Android SDK and NDK from Android Studio. It signs with `~/.android/mochy-native.keystore` and makes that key the first time.

**From an Intel Mac.** `scripts/release-from-mac.sh` builds macOS Intel and Apple Silicon plus Windows 64-bit and 32-bit into `dist/`. The Intel build is the Mac's own, so run it on an Intel Mac.

```bash
cargo install cargo-xwin
rustup target add aarch64-apple-darwin x86_64-pc-windows-msvc i686-pc-windows-msvc

./scripts/release-from-mac.sh               # everything, version taken from native/Cargo.toml
./scripts/release-from-mac.sh 1.0.1 mac     # only the Mac builds
./scripts/release-from-mac.sh 1.0.1 windows # only the Windows builds
```

The Windows builds go through cargo-xwin, which downloads Microsoft's C runtime and the Windows SDK the first time. The script reads the build keys from `~/.mochy-keys.env` when that file exists. Each cross build folder is a few GB, so the script deletes it when it's done. Set `KEEP_TARGETS=1` to keep them for faster rebuilds.

---

## If the build fails

- **An error from `alsa-sys`, or pkg-config can't find `alsa`.** The ALSA development package is missing. Install the build packages for your distro from above.
- **`link.exe` not found on Windows.** The Visual Studio Build Tools are missing, or **Desktop development with C++** wasn't ticked.
- **A download fails on the first build.** Cargo and the dictionary need the internet. Check your connection and build again, it picks up where it stopped.
- **Out of disk space.** Run `cargo clean` in `native/` to empty the build folder, then build again.
- **The app builds but the window won't open on Linux.** That's the Vulkan driver, see the [Linux guide](linux.md#the-window-doesnt-open-or-it-says-couldnt-find-a-graphics-card-to-draw-with).
- **Still stuck?** Open an [issue](https://github.com/ryukeicii/Mochy-Desktop/issues) with the full error text.
