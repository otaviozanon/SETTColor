<p align="center">
  <img src="assets/icon.png" width="112" alt="SETTColor icon">
</p>

# SETTColor

Per-game color profiles for Windows. SETTColor boosts saturation (digital vibrance) and, optionally, changes the resolution when a game gets focus — then restores everything when you leave it. A Rust rewrite of [vibranceGUI](https://github.com/juv/vibranceGUI), with no bundled third-party DLLs.

![SETTColor](assets/screenshot.png)

## Download

Grab `SETTColor.exe` from [Releases](../../releases/latest) and run it. Single portable executable, no installer.

Requires Windows 10/11 x64.

## GPU support

| GPU                      | Color controls                                             |
| ------------------------ | ---------------------------------------------------------- |
| AMD                      | Saturation, brightness, contrast, hue                      |
| NVIDIA                   | Digital vibrance, hue (not yet validated on real hardware) |
| Intel / laptops / others | Saturation unavailable; gamma controls still work          |

Every GPU also gets the gamma controls under **Advanced**: shadows, midtones, highlights and RGB gain. If the machine is hybrid, pick the GPU manually in **Settings → General**.

## Features

- **Per-game profiles** with independent values for each monitor.
- **User presets**: Default, Competitive, Vivid, Cinema.
- **Resolution switching** per profile, restored when you exit the game.
- **Desktop icon layouts per resolution**: like DesktopOK, positions are saved for each resolution and restored when it comes back.
- **Night mode** with a schedule and bedtime step, f.lux style.
- **Pause in games** option for night mode.
- **Compare**: hold a key to preview the original colors.
- **Import/export** profiles as JSON.
- **Tray app**: optional start with Windows, close-to-tray, and a notice when the profile changes.
- **Bilingual UI**: follows the Windows language (PT-BR / EN).
- **Updates**: checks GitHub once an hour, downloads the next release in the background and installs it from Settings.

## Shortcuts

| Keys                | Action               |
| ------------------- | -------------------- |
| `Ctrl+Alt+V`        | Profiles on/off      |
| `Ctrl+Alt+C`        | Next profile         |
| `Ctrl+Alt+B` (hold) | Show original colors |

All shortcuts can be changed in **Settings → Shortcuts**.

## License

MIT. See [LICENSE](LICENSE).
