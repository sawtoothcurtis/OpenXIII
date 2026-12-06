# openxiii-update

At launch of the released game, before its window opens, OpenXIII asks GitHub which release is
the latest. When it is newer than this build, a small system window says so.

On Windows: **Download and install**, **Later** or **Don't ask again**. Installing:

1. Asks the GitHub API for the release's package of this build (`OpenXIII-Enhanced-windows.zip` or
   `OpenXIII-Classic-windows.zip`): its size and its SHA-256 (the `digest` GitHub publishes). When
   they are missing, or the install folder cannot be written, the release page opens instead.
2. Copies the program to `%TEMP%\OpenXIII-update` as a helper, starts it and closes OpenXIII.
3. The helper, in a window with a progress bar and a Cancel button: downloads the package (the
   address is built from the version, `releases/download/v<version>/<package>`, never taken from an
   answer), checks its exact size and SHA-256, unpacks it with the system's `tar.exe`, and puts every
   file of its `OpenXIII` folder in place of the old one. Any error, or Cancel, puts every file back:
   the old version stays intact. Files the package does not have (the player's mods) stay as they are.
4. Starts `XIII.exe` again: the new version, or the old one with a message saying why.

Saves and settings are in `%APPDATA%\OpenXIII`, never in the install folder, so they are kept.

On Linux: **Open the download page**, **Later** or **Don't ask again**; the player updates by hand.

- One request per launch, to `github.com` only (the address `releases/latest` redirects to).
  Nothing is sent about the player or the machine.
- Turned off by "Don't ask again", or by `Auto=false` in `update.ini` (next to `OpenXIII.ini`).
  On Android: the launcher's "Say when a new version exists" button (open it with the icon's
  "Game folder" shortcut); the notice is `android/app/src/main/java/org/openxiii/UpdateNotice.java`.
- For a release to be noticed: tag it `v<version>` (for example `v0.2.0`), with a version above
  `[workspace.package] version` in `Cargo.toml` (Android: `versionName` in
  `android/app/build.gradle`), and mark it as the latest release on GitHub. For Windows to install
  it, attach both Windows zips under these exact names, each holding the `OpenXIII` folder.
