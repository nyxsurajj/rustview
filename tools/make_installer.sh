#!/bin/bash
# Setup.exe, a portable .zip and the files for updates, in dist/: tools/make_installer.sh [address of the updates]
# The version is the one in Cargo.toml. Put everything from dist/ where the address says, and older versions update themselves.
# For GitHub: https://github.com/<name>/<repository>/releases/latest/download, and dist/* are the files of a release.
# Needs the .NET 8 runtime; Velopack's packer is fetched once into target/vpk. PROFILE=quick for trying it out; OUT for another folder.
set -e
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$HOME/AppData/Local/bin/NASM:$PATH"
VPK_VERSION=1.2.161 OUT=${OUT:-dist} PROFILE=${PROFILE:-release} STAGE=target/stage
[ -n "$1" ] && export RUSTVIEW_UPDATES="$1"
version=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
if [ ! -f target/vpk/tools/net8.0/any/vpk.dll ]; then
    mkdir -p target/vpk
    curl -sfL -o target/vpk.nupkg "https://api.nuget.org/v3-flatcontainer/vpk/$VPK_VERSION/vpk.$VPK_VERSION.nupkg"
    python -I -c "import zipfile; zipfile.ZipFile('target/vpk.nupkg').extractall('target/vpk')"
    rm target/vpk.nupkg
fi
[ -n "$NOBUILD" ] || cargo build --profile "$PROFILE" --bin rustview
rm -rf "$STAGE"; mkdir -p "$STAGE"
cp "target/$PROFILE/rustview.exe" THIRD-PARTY-NOTICES.md THIRD-PARTY-LICENSES.txt "$STAGE/"
dotnet target/vpk/tools/net8.0/any/vpk.dll -x -y --skip-updates pack --packId rustview-app --packVersion "$version" --packDir "$STAGE" --mainExe rustview.exe \
    --packTitle rustview --packAuthors rustview --icon assets/icon/app.ico --shortcuts StartMenuRoot --skipVeloAppCheck --outputDir "$OUT"
rm -rf "$STAGE"; ls -la "$OUT"
