# rustview

A fast, native image viewer for Windows 10 and 11. (Working name: it is set in `APP_NAME` in `src/lib.rs` and `name` in `Cargo.toml`.)

    rustview.exe <picture or folder>
    rustview.exe --register      add it to "Open with" for this user (--unregister removes it)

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

JPEG, PNG, AVIF, JPEG XL, GIF, BMP, TIFF, ICO, JPEG XR and DDS work on every Windows. WebP, HEIC, AVIF made of tiles and undeveloped RAW need the codec from the Microsoft Store; RAW files with an embedded full-size JPEG need none.
Colour profiles in files are converted to sRGB (the profile of the monitor is not used).
Videos (MP4, MOV, MKV, WebM, AVI, WMV and others) are played by Windows itself, on the graphics card: what it has no codec for (some HEVC and AV1) needs one from the Store.
The ✦ button removes the background of a picture or enlarges it two or four times. Both run on this computer, in the machine learning engine that is a part of Windows. The model for backgrounds (170 MB) is fetched once, after asking.
Not there yet: SVG, PSD.

## Installing

`bash tools/make_installer.sh` makes `dist/rustview-app-win-Setup.exe` (for this user, no administrator needed), and a portable .zip. Installed, the program is in the start menu, in "Open with" and among the programs Settings offers as default apps; removing it leaves nothing behind.

`bash tools/make_installer.sh https://github.com/<name>/<repository>/releases/latest/download` makes a program that also updates itself: put all files of `dist/` into each release there. It looks once a day, checks what it fetched against the published hash, and puts it in place when the window is closed. Without an address nothing is ever looked for.
The installer is not signed: Windows warns about it until it is signed with a certificate (`--signTemplate` of Velopack).

## Development

NASM has to be in the path (`winget install NASM.NASM`): the AVIF decoder is partly assembly.

    cargo test
    cargo build --release                 (--profile quick builds faster)
    target/release/examples/fuzz.exe 40 <scratch folder> <pictures...>     damaged files must not end the program
    python tools/make_images.py bench-images
    bash tools/bench.sh 5 <other viewer.exe> bench-images/12mp/12mp.jpg
    cd tools && python check_bars.py ../target/release/rustview.exe <folder for screenshots>
    bash tools/make_videos.sh <folder> && cd tools && python check_video.py ../target/release/rustview.exe <folder for screenshots> <folder>
    cd tools && python check_ai.py ../target/release/rustview.exe <folder for screenshots> <photo>
    cd tools && python check.py ../target/release/rustview.exe <folder for screenshots>

Code and models from other projects: see THIRD-PARTY-NOTICES.md. Libraries: THIRD-PARTY-LICENSES.txt (`python tools/make_notices.py` after changing them).
