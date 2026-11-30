# OpenXIII

An open-source reimplementation of **XIII** (Ubisoft, 2003), reverse-engineered from the original PC game.
Runs on Windows and Android.

You need your own copy of the PC version (Steam or GOG): OpenXIII contains none of the game's files.

Not affiliated with or endorsed by Ubisoft.

**Download:** [Windows (Enhanced)](https://github.com/sawtoothcurtis/OpenXIII/releases/latest/download/OpenXIII-Enhanced-windows.zip) ·
[Windows (Classic)](https://github.com/sawtoothcurtis/OpenXIII/releases/latest/download/OpenXIII-Classic-windows.zip) ·
[Android (Enhanced)](https://github.com/sawtoothcurtis/OpenXIII/releases/latest/download/OpenXIII-Enhanced-android.apk) ·
[Android (Classic)](https://github.com/sawtoothcurtis/OpenXIII/releases/latest/download/OpenXIII-Classic-android.apk)

## Features

- Modern resolutions and aspect ratios (widescreen, ultrawide).
- New Enhanced graphics settings, with an Original mode to play the game as it was.
- A split-screen co-op mod for the campaign, and multiplayer (split screen and LAN).
- Controller support, with its own settings and the console versions' aim assist.
- Android port, with touch controls or a controller.
- Modding API (TOML and Lua), with examples and [documentation](docs/modding/README.md).

## Install

**Windows**

1. Download a Windows zip and unzip it anywhere:
   - [Enhanced](https://github.com/sawtoothcurtis/OpenXIII/releases/latest/download/OpenXIII-Enhanced-windows.zip): Enhanced graphics settings, the co-op mod and mod support;
   - [Classic](https://github.com/sawtoothcurtis/OpenXIII/releases/latest/download/OpenXIII-Classic-windows.zip): the original game only, without enhancements or mods.
2. Run `XIII.exe` and select your original game's folder (`XIII` or its `System` folder).

**Android** (64-bit)

1. Copy your original game's folder to the phone.
2. Download an APK on the phone and install it: [Enhanced](https://github.com/sawtoothcurtis/OpenXIII/releases/latest/download/OpenXIII-Enhanced-android.apk) (the XIII app)
   or [Classic](https://github.com/sawtoothcurtis/OpenXIII/releases/latest/download/OpenXIII-Classic-android.apk) (the XIII Classic app). Both can be installed side by side.
3. Open OpenXIII and pick that folder.

Settings and saves are in `%APPDATA%\OpenXIII` (Windows) or the app's storage (Android). The game checks for
updates at startup.

## Modding tools

**XIIIModels** browses the 3D models of your copy of XIII in your web browser (turn them, play
the characters' animations) and exports them: static meshes, characters with their skeleton and
animations, and textures, in OBJ, glTF/GLB, FBX, BVH, PSK/PSA (Unreal ActorX) or ASE (XIIIEd),
at real size or in game units. It only reads the game's files; the models and textures belong to
Ubisoft, so use them for personal projects and mods only.

Build it from source on Windows with `scripts\xiiimodels\build.ps1`. Documentation:
[docs/model-export.md](docs/model-export.md).

## Build from source

With Rust (https://rustup.rs), on Windows:

```
cargo build --release -p openxiii-viewer --features improved,dx11
```

This gives `target\release\oxiii-view.exe` (the Enhanced `XIII.exe`). With `--features dx11` only, you get the
Classic `XIII.exe`: the original game only, without Enhanced graphics or mods.

Android: run `android/build-apk.ps1` (see the comments at its top); `OXIII_IMPROVED=1` gives the Enhanced app,
without it the Classic app.

Tests: `cargo test`, with `OXIII_GAME` set to the game's folder.

## Credits

OpenXIII was developed by Claude Code.

## License

OpenXIII is free software under the GNU General Public License v3.0 or later (see `LICENSE`). Third-party
code keeps its own licence: see `THIRD-PARTY.md`.
