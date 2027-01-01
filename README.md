# rustview

A fast viewer for pictures and videos, for Windows 10 and 11. Written in Rust, without a browser or a framework inside.

![A photo of a boat in rustview, with the folder's pictures as a strip of film below](docs/viewer.jpg)

**[Download](https://github.com/nyxsurajj/rustview/releases/latest)**: `rustview-app-win-Setup.exe` installs it for you alone, without an administrator. The portable .zip needs no installing. Both keep themselves up to date: each time the program is opened it looks for a new version, fetches it and offers to restart; otherwise it is put in place after you have closed the window. *⋯*, *Check for updates* looks again.
The installer is not signed yet, so Windows warns about it: *More info*, *Run anyway*.

- **Only the photo.** It has the whole window. Move the mouse and the controls come, leave it alone and they go again. *⋯*, *Keep controls visible* makes them stay.
- **Fast.** On the PC it was made on, a 12 megapixel photo is on screen a tenth of a second after the program is started. The next picture is loaded before you ask for it.
- **Smooth.** Zooming goes to the point under the mouse and can be turned round half way, a photo can be thrown, and a frame costs the same for 50 megapixels as for 5. The arrow keys wait for nothing.
- **Opens** JPEG, PNG, GIF, WebP, AVIF, JPEG XL, HEIC, TIFF, BMP, camera RAW, and plays MP4, MOV, MKV, WebM, AVI and WMV.
- **Edits**: crop, turn, flip, resize, brightness, contrast, saturation, warmth. Always into a new file, unless you choose the old one.
- **AI on your own computer**: removes backgrounds, enlarges two or four times, reads the text in a picture. No picture leaves it.
- Slide show, details with a histogram, renaming, printing, sharing, colour profiles, HDR pictures.

![The background of a picture removed](docs/cut-out.jpg)

## Opening your pictures with it

- **Always:** *⋯*, *Make default…* shows which kinds of files open here already and opens the right page of Windows' Settings. Windows wants each kind confirmed there by yourself.
- **Now and then:** right-click a picture or a folder in Explorer, *Open with rustview*. Windows 11 has it under *Show more options*, and always under *Open with*.
- Or drop a file or a folder on the window, or press Ctrl+O.

## Keys

| Key | |
|---|---|
| Right, Space, PgDn / Left, Backspace, PgUp | next / previous |
| Home / End | first / last |
| Wheel, + / - ; drag | zoom; pan. The top of the photo moves the window |
| 0 / 1 / double click | fit / 100 % / switch between them |
| Right click | everything else |
| R / Shift+R | rotate (on screen only; the file is not changed) |
| F11, Enter / F5 | full screen / slide show |
| E ; Ctrl+S | edit: crop, turn, flip, brightness, contrast, saturation, warmth ; save as a new file |
| I / F / T | details / strip of the folder's pictures / find text in the picture (Windows' own recognition, on this PC) |
| Ctrl+O / F2 / Ctrl+P | open / rename / print |
| Ctrl+C / Ctrl+Shift+C / Del | copy / copy the path / move to the Recycle Bin |
| Tab, Enter | go through the buttons, press one |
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
JPEG, PNG, AVIF, JPEG XL, GIF, BMP, TIFF, ICO, JPEG XR and DDS work on every Windows. WebP, HEIC, AVIF made of tiles and undeveloped RAW need the codec from the Microsoft Store (the program says so and leads there); RAW files with an embedded full-size JPEG need none.
Videos are played by Windows itself, on the graphics card: what it has no codec for (some HEVC and AV1) needs one from the Store.
Colour profiles in files are converted to sRGB; the profile of the monitor is not used.
The model that removes backgrounds (170 MB) is fetched once, after asking. Apart from that and looking for a new version when it is opened, the program does not use the network.
Not there yet: SVG, PSD.

## Building

NASM has to be in the path (`winget install NASM.NASM`): the AVIF decoder is partly assembly.

    cargo build --release                 (--profile quick builds faster)
    rustview.exe --register               adds it to "Open with" and to Explorer's right click for this user, --unregister removes it

`bash tools/make_installer.sh` makes the installer and a portable .zip in `dist/`. With the address of this repository's releases, `https://github.com/nyxsurajj/rustview/releases/latest/download`, the program also updates itself: all files of `dist/` belong into the release then. What it fetches is checked against the published hash, and put in place after the window was closed. Without an address nothing is ever looked for.

## Checks

    cargo test
    target/release/examples/fuzz.exe 40 <scratch folder> <pictures...>     damaged files must not end the program
    python tools/make_images.py bench-images
    bash tools/bench.sh 5 <other viewer.exe> bench-images/12mp/12mp.jpg
    cd tools && python check_bars.py ../target/release/rustview.exe <folder for screenshots>     likewise check_menu.py, check_window.py, check_motion.py, check_sound.py
    bash tools/make_videos.sh <folder> && cd tools && python check_video.py ../target/release/rustview.exe <folder for screenshots> <folder>
    cd tools && python check_ai.py ../target/release/rustview.exe <folder for screenshots> <photo>
    cd tools && python check.py ../target/release/rustview.exe <folder for screenshots>

Code and models from other projects: see THIRD-PARTY-NOTICES.md. Libraries: THIRD-PARTY-LICENSES.txt (`python tools/make_notices.py` after changing them).
