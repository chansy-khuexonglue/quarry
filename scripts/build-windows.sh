#!/usr/bin/env bash
# Cross-compiles Quarry for 64-bit Windows inside Docker (no tools needed on
# the host besides Docker) and packages it into ./dist/windows:
#
#   dist/Quarry-<version>-windows-x64.zip     portable: unzip and run Quarry.exe
#   dist/Quarry-<version>-windows-x64-setup.exe  installer (Start menu, uninstaller)
#
# The build uses the GNU toolchain (MinGW-w64). The executable is not code-signed,
# so Windows SmartScreen will warn on first launch ("More info" → "Run anyway").
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
TARGET="x86_64-pc-windows-gnu"
IMAGE="quarry-windows-builder"
OUT="$ROOT/dist/windows"

step() { printf '\n\033[1;35m▸ %s\033[0m\n' "$*"; }

step "Preparing build image ($IMAGE)"
docker build -q -t "$IMAGE" - <<'DOCKERFILE' >/dev/null
FROM rust:1-bookworm
RUN apt-get update \
 && apt-get install -y --no-install-recommends mingw-w64 nsis zip \
 && rm -rf /var/lib/apt/lists/* \
 && rustup target add x86_64-pc-windows-gnu
DOCKERFILE

step "Building Quarry $VERSION for $TARGET"
# Build artifacts live in a Docker volume, not the bind-mounted project: rustc
# memory-maps its outputs, which can crash (SIGBUS) on macOS host mounts.
# The cargo registry is cached in another volume between runs.
JOBS="${JOBS:-6}"
mkdir -p "$ROOT/target/windows"
docker run --rm \
  -v "$ROOT":/src -w /src \
  -v quarry-cargo-registry:/usr/local/cargo/registry \
  -v quarry-windows-target:/target \
  -e CARGO_TARGET_DIR=/target \
  "$IMAGE" \
  sh -c "cargo build --release --locked -j $JOBS -p quarry-app --target $TARGET \
         && cp /target/$TARGET/release/quarry.exe /src/target/windows/quarry.exe"

EXE="target/windows/quarry.exe"
step "Packaging"
rm -rf "$OUT"
mkdir -p "$OUT/Quarry"
cp "$EXE" "$OUT/Quarry/Quarry.exe"
cp README.md "$OUT/Quarry/README.md"
ZIP="$ROOT/dist/Quarry-$VERSION-windows-x64.zip"
rm -f "$ZIP"
(cd "$OUT" && zip -qr "$ZIP" Quarry)

# Installer (NSIS, run inside the same image)
cat > "$OUT/installer.nsi" <<NSI
Unicode true
!include "MUI2.nsh"
Name "Quarry"
OutFile "/src/dist/Quarry-$VERSION-windows-x64-setup.exe"
InstallDir "\$LOCALAPPDATA\\Programs\\Quarry"
RequestExecutionLevel user
!define MUI_ICON "/src/assets/icon/quarry.ico"
!define MUI_UNICON "/src/assets/icon/quarry.ico"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
Section "Install"
  SetOutPath "\$INSTDIR"
  File "/src/dist/windows/Quarry/Quarry.exe"
  WriteUninstaller "\$INSTDIR\\Uninstall.exe"
  CreateDirectory "\$SMPROGRAMS\\Quarry"
  CreateShortcut "\$SMPROGRAMS\\Quarry\\Quarry.lnk" "\$INSTDIR\\Quarry.exe"
  CreateShortcut "\$DESKTOP\\Quarry.lnk" "\$INSTDIR\\Quarry.exe"
  WriteRegStr HKCU "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Quarry" "DisplayName" "Quarry"
  WriteRegStr HKCU "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Quarry" "DisplayVersion" "$VERSION"
  WriteRegStr HKCU "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Quarry" "DisplayIcon" "\$INSTDIR\\Quarry.exe"
  WriteRegStr HKCU "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Quarry" "UninstallString" "\$INSTDIR\\Uninstall.exe"
SectionEnd
Section "Uninstall"
  Delete "\$INSTDIR\\Quarry.exe"
  Delete "\$INSTDIR\\Uninstall.exe"
  RMDir "\$INSTDIR"
  Delete "\$SMPROGRAMS\\Quarry\\Quarry.lnk"
  RMDir "\$SMPROGRAMS\\Quarry"
  Delete "\$DESKTOP\\Quarry.lnk"
  DeleteRegKey HKCU "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Quarry"
SectionEnd
NSI
docker run --rm -v "$ROOT":/src "$IMAGE" makensis -V2 /src/dist/windows/installer.nsi

step "Done"
du -sh "$OUT/Quarry/Quarry.exe" "$ZIP" "$ROOT/dist/Quarry-$VERSION-windows-x64-setup.exe" | sed 's/^/  /'
