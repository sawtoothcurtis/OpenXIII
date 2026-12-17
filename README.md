# OpenXIII

An open-source reimplementation of **XIII** (Ubisoft, 2003), reverse-engineered from the original PC game.
Runs on Windows and Android, and on Linux and Steam Deck with Proton.

You need your own copy of the PC version (Steam or GOG): OpenXIII contains none of the game's files.

Not affiliated with or endorsed by Ubisoft.

**Download:** [Windows (Enhanced)](https://github.com/sawtoothcurtis/OpenXIII/releases/latest/download/OpenXIII-Enhanced-windows.zip) ·
[Windows (Classic)](https://github.com/sawtoothcurtis/OpenXIII/releases/latest/download/OpenXIII-Classic-windows.zip) ·
[Android (Enhanced)](https://github.com/sawtoothcurtis/OpenXIII/releases/latest/download/OpenXIII-Enhanced-android.apk) ·
[Android (Classic)](https://github.com/sawtoothcurtis/OpenXIII/releases/latest/download/OpenXIII-Classic-android.apk)

## Features

- Modern resolutions and aspect ratios (widescreen, ultrawide).
- Graphics settings with three modes: Original (the 2003 PC game's look), Enhanced (every
  improvement on) and Custom, where each improvement has its own line on the Enhancements page.
- A co-op mod for the campaign, for two players in split screen or over a local network (LAN),
  PC and Android together, and multiplayer (split screen and LAN).
- Controller support, with its own settings and the console versions' aim assist.
- Android port, with touch controls or a controller.
- Modding API (TOML and Lua), with examples and [documentation](docs/modding/README.md).
- Extras: cut levels (Bar fight) rebuilt from your own copy of the XIII PS2 build (22 May 2003).

## Install

**Windows**

1. Download a Windows zip and unzip it anywhere:
   - [Enhanced](https://github.com/sawtoothcurtis/OpenXIII/releases/latest/download/OpenXIII-Enhanced-windows.zip): the graphics settings (Original, Enhanced or Custom), campaign co-op (split screen and LAN) and mod support;
   - [Classic](https://github.com/sawtoothcurtis/OpenXIII/releases/latest/download/OpenXIII-Classic-windows.zip): the original game only, without enhancements or mods.
2. Run `XIII.exe` and select your original game's folder (`XIII` or its `System` folder).

**Linux and Steam Deck**

Unzip a Windows zip, add its `XIII.exe` to Steam as a non-Steam game and force a Proton version in its
compatibility settings. The first time, select your original game's folder.

**Android** (64-bit)

1. Copy your original game's folder to the phone.
2. Download an APK on the phone and install it: [Enhanced](https://github.com/sawtoothcurtis/OpenXIII/releases/latest/download/OpenXIII-Enhanced-android.apk) (the OpenXIII app)
   or [Classic](https://github.com/sawtoothcurtis/OpenXIII/releases/latest/download/OpenXIII-Classic-android.apk) (the OpenXIII Classic app). Both can be installed side by side.
3. Open OpenXIII and pick that folder.

**Campaign co-op over LAN** (Enhanced): both players need the same OpenXIII version, the same mods and
their own copy of the game, on the same network or VPN. One player picks Co-op > Host LAN game, the other
Co-op > Join LAN game.

Settings and saves are in `%APPDATA%\OpenXIII` (Windows) or in `OpenXIII/save` on the phone's internal storage
(Android). The game checks for updates at startup; on Windows, "Download and install" installs the new release
and restarts the game. On Android, install a new version over the old one, without uninstalling it first.

## Modding tools

Two Windows tools come as separate downloads on the release page. Both work with your copy of
the **original XIII** (Steam or GOG); you do not need OpenXIII to use them.

**XIIIModels** (`XIIIModels-windows.zip`) browses the 3D models of your copy of XIII in your web
browser (turn them, play the characters' animations) and exports them: static meshes, characters
with their skeleton and animations, and textures, in OBJ, glTF/GLB, FBX, BVH, PSK/PSA (Unreal
ActorX) or ASE (XIIIEd), at real size or in game units. It only reads the game's files and never
changes them; the models and textures belong to Ubisoft, so use them for personal projects and
mods only. It also opens the preserved prototype builds (Xbox and PS2 discs or `.umd` archives,
the PC multiplayer beta, the 2002 editor), PS2 characters included. Documentation: [docs/model-export.md](docs/model-export.md); build it yourself with
`scripts\xiiimodels\build.ps1`.

**XIIIEd Kit** (`XIIIEd-Kit-windows.zip`) is for levels made with XIIIEd, the original game's
level editor:
- `OXKit.u` adds `OXSequence` (a list of steps: wait, trigger an event, show a message, play a
  sound, make a character walk or play an animation, wait for an event, complete an objective)
  and `OXSound` (a sound switched on and off). No code: you fill in fields.
- `XIIISoundBank.exe` puts your own WAV or OGG sounds into your level's sound bank, so XIIIEd
  picks them like the game's own sounds.

A level made with the kit plays in the original XIII and in OpenXIII Enhanced. Only the
`WaveFile` fields (a WAV/OGG straight from a mod's `sounds` folder) are OpenXIII-only; the
original game ignores them and plays `GameSound`. Guide:
[docs/modding/xiiied-kit.md](docs/modding/xiiied-kit.md).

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

OpenXIII was developed by Claude (Anthropic), with Claude Code: Claude is the author of its commits.

## License

OpenXIII is free software under the GNU General Public License v3.0 or later (see `LICENSE`). Third-party
code keeps its own licence: see `THIRD-PARTY.md`.
