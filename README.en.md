# RQuickLook

**Press Space in Windows Explorer to preview the selected file instantly.** [Français](README.md)

![An image and a source file shown by RQuickLook](docs/images/apercu.png)

- **Fast**: a 64 KiB text file appears in 54 ms (95th percentile, on the development machine).
- **Light**: about 2 MiB of memory when idle. No embedded browser, no account, no data sent.
- **Careful**: images, PDFs, audio and videos are decoded in an isolated process with no access to your other files or the network.
- **Keyboard friendly**: Explorer keeps the focus. Space stays a space while renaming or searching.

Previews text and code, images, PDF pages, ZIP contents and folders, plays videos, audio and animated GIFs, and shows Windows thumbnails for Office documents.

## Install

Get the file for your computer from the [latest release](https://github.com/WinstoneDev/RQuickLook/releases/latest): `setup-x64` for most PCs, `setup-arm64` for ARM PCs, `setup-x86` for 32-bit Windows 10. Portable ZIP files are available too. No administrator rights needed. The app then updates itself: it checks GitHub once a day, which can be turned off from the notification area.

The program is not code-signed, so Windows SmartScreen may show a warning. Each release includes checksums and a build attestation.

Built and tried on Windows 11. The installer accepts Windows 10 (1809 or later), which has not been tested. The application and its installer are in English and French, following the Windows display language.

## Keys

| Key | Action |
| --- | --- |
| Space | Open or close the preview, in Explorer, on the desktop and in Open and Save dialogs |
| Arrows | Select another file in Explorer, the preview follows |
| Esc | Close and return the focus |

Click the preview for more: `+` `-` `0` zoom, `R` rotate, `W` wrap lines, `T` theme. In text files, select with the mouse, Shift + arrows or Ctrl+A and copy with Ctrl+C. Ctrl+F searches, F3 goes to the next match. In PDFs, drag over words to select them. In videos and audio, click or press Enter to pause, use left and right to jump five seconds, up and down for the volume, `M` to mute, `<` `>` for the speed and `S` for subtitles (an SRT or VTT file with the same name).

Documentation is in French. Issues are welcome in English. [MIT license](LICENSE).
