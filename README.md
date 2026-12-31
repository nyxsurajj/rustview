# rustview

A fast viewer for pictures and videos, for Windows 10 and 11. Written in Rust, without a browser or a framework inside.

![rustview showing a picture, with the strip of the folder below](docs/viewer.jpg)

**[Download](https://github.com/SurajYT69/rustview/releases/latest)**: `rustview-app-win-Setup.exe` installs it for you alone, without an administrator, and keeps it up to date. The portable .zip needs no installing.
The installer is not signed yet, so Windows warns about it: *More info*, *Run anyway*.

- **Fast.** On the PC it was made on, a 12 megapixel photo is on screen a tenth of a second after the program is started. The next picture is loaded before you ask for it.
- **Opens** JPEG, PNG, GIF, WebP, AVIF, JPEG XL, HEIC, TIFF, BMP, camera RAW, and plays MP4, MOV, MKV, WebM, AVI and WMV.
- **Edits**: crop, turn, flip, resize, brightness, contrast, saturation, warmth. Always into a new file, unless you choose the old one.
- **AI on your own computer**: removes backgrounds, enlarges two or four times, reads the text in a picture. No picture leaves it.
- Slide show, details, printing, sharing, colour profiles, HDR pictures.

![The background of a picture removed](docs/cut-out.jpg)

## Keys

| Key | |
|---|---|
| Right, Space, PgDn / Left, Backspace, PgUp | next / previous |
| Home / End | first / last |
| Wheel, + / - ; drag | zoom; pan |
| 0 / 1 / double click | fit / 100 % / switch between them |
| R / Shift+R | rotate (on screen only; the file is not changed) |
| F11, Enter / F5 | full screen / slide show |
| E ; Ctrl+S | edit: crop, turn, flip, brightness, contrast, saturation, warmth ; save as a new file |
| I / F / T | details / strip of the folder's pictures / find text in the picture (Windows' own recognition, on this PC) |
| Ctrl+P | print |
| Ctrl+C / Del | copy / move to the Recycle Bin |
| Esc | leave editing or full screen, close |

While a video is shown:

| Key | |
|---|---|
| Space, K / M | play or pause / mute |
| J / L ; Ctrl+Left / Right | ten / five seconds back and on |
| Up / Down | louder / quieter |
| , / . | one frame back / on |
| double click | full screen |

## What needs what

Windows 11 or 10, 64 bit. So far it was only tried on Windows 11.
JPEG, PNG, AVIF, JPEG XL, GIF, BMP, TIFF, ICO, JPEG XR and DDS work on every Windows. WebP, HEIC, AVIF made of tiles and undeveloped RAW need the codec from the Microsoft Store; RAW files with an embedded full-size JPEG need none.
Videos are played by Windows itself, on the graphics card: what it has no codec for (some HEVC and AV1) needs one from the Store.
Colour profiles in files are converted to sRGB; the profile of the monitor is not used.
The model that removes backgrounds (170 MB) is fetched once, after asking. Apart from that and looking for a new version once a day, the program does not use the network.
Not there yet: SVG, PSD.

## Building

NASM has to be in the path (`winget install NASM.NASM`): the AVIF decoder is partly assembly.

    cargo build --release                 (--profile quick builds faster)
    rustview.exe --register               adds it to "Open with" for this user, --unregister removes it

`bash tools/make_installer.sh` makes the installer and a portable .zip in `dist/`. With the address of this repository's releases, `https://github.com/SurajYT69/rustview/releases/latest/download`, the program also updates itself: all files of `dist/` belong into the release then. What it fetches is checked against the published hash, and put in place when the window is closed. Without an address nothing is ever looked for.

## Checks

    cargo test
    target/release/examples/fuzz.exe 40 <scratch folder> <pictures...>     damaged files must not end the program
    python tools/make_images.py bench-images
    bash tools/bench.sh 5 <other viewer.exe> bench-images/12mp/12mp.jpg
    cd tools && python check_bars.py ../target/release/rustview.exe <folder for screenshots>
    bash tools/make_videos.sh <folder> && cd tools && python check_video.py ../target/release/rustview.exe <folder for screenshots> <folder>
    cd tools && python check_ai.py ../target/release/rustview.exe <folder for screenshots> <photo>
    cd tools && python check.py ../target/release/rustview.exe <folder for screenshots>

Code and models from other projects: see THIRD-PARTY-NOTICES.md. Libraries: THIRD-PARTY-LICENSES.txt (`python tools/make_notices.py` after changing them).
