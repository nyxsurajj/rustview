# rustview

A fast, native image viewer for Windows 10 and 11. (Working name: it is set in `APP_NAME` in `src/lib.rs` and `name` in `Cargo.toml`.)

    rustview.exe <picture or folder>
    rustview.exe --register      add it to "Open with" for this user (--unregister removes it)

| Key | |
|---|---|
| Right, Space, PgDn / Left, Backspace, PgUp | next / previous |
| Home / End | first / last |
| Wheel, + / - ; drag | zoom; pan |
| F, 0 / 1 / double click | fit / 100 % / switch between them |
| R / Shift+R | rotate (on screen only; the file is not changed) |
| F11, Enter / F5 | full screen / slide show |
| Ctrl+C / Del | copy / move to the Recycle Bin |
| Esc | leave full screen, close |

JPEG, PNG, GIF, BMP, TIFF, ICO, JPEG XR and DDS work on every Windows. WebP, HEIC, AVIF and undeveloped RAW need the codec from the Microsoft Store; RAW files with an embedded full-size JPEG need none.
Colour profiles in files are converted to sRGB (the profile of the monitor is not used).
Not there yet: SVG, PSD, JPEG XL, printing.

## Development

    cargo test
    cargo build --release                 (--profile quick builds faster)
    python tools/make_images.py bench-images
    bash tools/bench.sh 5 <other viewer.exe> bench-images/12mp/12mp.jpg
    cd tools && python check.py ../target/release/rustview.exe <folder for screenshots>

Code from other projects: see THIRD-PARTY-NOTICES.md.
