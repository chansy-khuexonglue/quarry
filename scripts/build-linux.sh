#!/usr/bin/env bash
# Builds Quarry for Linux (x86_64 and arm64) inside Docker (no tools needed on
# the host besides Docker) and packages it into ./dist:
#
#   dist/Quarry-<version>-linux-<arch>.tar.gz   portable: unpack, run ./quarry
#                                               (./install.sh adds a menu entry)
#   dist/quarry_<version>_<deb-arch>.deb        Debian / Ubuntu package
#
# The architecture matching the Docker host builds natively; the other is
# cross-compiled with Debian's cross toolchain (no slow emulation).
# `ARCHES="x86_64"` builds only one.
#
# Runtime needs: glibc 2.36+ (Debian 12 / Ubuntu 22.10 or newer), OpenSSL 3,
# a Vulkan or EGL (OpenGL) driver, and X11 or Wayland (winit loads the X11,
# xkbcommon and graphics libraries at runtime; the .deb depends on them).
# File dialogs use the XDG desktop portal.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
IMAGE="quarry-linux-builder"
ARCHES="${ARCHES:-x86_64 aarch64}"
JOBS="${JOBS:-6}"

step() { printf '\n\033[1;35m▸ %s\033[0m\n' "$*"; }

step "Preparing build image ($IMAGE)"
# Both architectures' OpenSSL headers, plus the cross compiler for whichever
# one the image is not running as.
docker build -q -t "$IMAGE" - <<'DOCKERFILE' >/dev/null
FROM rust:1-bookworm
RUN set -e; native="$(dpkg --print-architecture)"; \
    if [ "$native" = arm64 ]; then foreign=amd64; cross="gcc-x86-64-linux-gnu libc6-dev-amd64-cross"; \
    else foreign=arm64; cross="gcc-aarch64-linux-gnu libc6-dev-arm64-cross"; fi; \
    dpkg --add-architecture "$foreign"; \
    apt-get update; \
    apt-get install -y --no-install-recommends pkg-config $cross \
      libssl-dev "libssl-dev:$foreign"; \
    rm -rf /var/lib/apt/lists/*; \
    rustup target add x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu
DOCKERFILE

mkdir -p "$ROOT/target/linux" "$ROOT/dist"
for ARCH in $ARCHES; do
  case "$ARCH" in
    x86_64) DEB_ARCH=amd64 ;;
    aarch64) DEB_ARCH=arm64 ;;
    *) echo "Unknown architecture: $ARCH (use x86_64 or aarch64)" >&2; exit 1 ;;
  esac
  TARGET="$ARCH-unknown-linux-gnu"
  TU="$(echo "$TARGET" | tr 'a-z-' 'A-Z_')"
  T_="$(echo "$TARGET" | tr '-' '_')"

  step "Building Quarry $VERSION for $TARGET"
  # Artifacts live in a Docker volume, not the bind-mounted project: rustc
  # memory-maps its outputs, which can crash (SIGBUS) on macOS host mounts.
  # The cross settings are harmless when the target is the native one.
  docker run --rm \
    -v "$ROOT":/src -w /src \
    -v quarry-cargo-registry:/usr/local/cargo/registry \
    -v quarry-linux-target:/target \
    -e CARGO_TARGET_DIR=/target \
    -e "CARGO_TARGET_${TU}_LINKER=$ARCH-linux-gnu-gcc" \
    -e "CC_${T_}=$ARCH-linux-gnu-gcc" \
    -e "AR_${T_}=$ARCH-linux-gnu-ar" \
    -e PKG_CONFIG_ALLOW_CROSS=1 \
    -e "PKG_CONFIG_PATH=/usr/lib/$ARCH-linux-gnu/pkgconfig" \
    "$IMAGE" \
    sh -c "cargo build --release --locked -j $JOBS -p quarry-app --target $TARGET \
           && cp /target/$TARGET/release/quarry /src/target/linux/quarry-$ARCH"

  step "Packaging $ARCH"
  STAGE="$ROOT/dist/linux/Quarry-$VERSION-linux-$ARCH"
  rm -rf "$STAGE"
  mkdir -p "$STAGE"
  cp "target/linux/quarry-$ARCH" "$STAGE/quarry"
  cp assets/icon/quarry-256.png "$STAGE/quarry.png"
  cp README.md "$STAGE/README.md"
  cat > "$STAGE/quarry.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Quarry
GenericName=Database Manager
Comment=Manage MySQL, PostgreSQL and SQLite databases
Exec=quarry
Icon=quarry
Terminal=false
Categories=Development;Database;
StartupWMClass=quarry
DESKTOP
  cat > "$STAGE/install.sh" <<'INSTALL'
#!/bin/sh
# Installs Quarry for the current user (~/.local), with a menu entry.
set -e
cd "$(dirname "$0")"
mkdir -p ~/.local/bin ~/.local/share/applications ~/.local/share/icons/hicolor/256x256/apps
install -m 755 quarry ~/.local/bin/quarry
install -m 644 quarry.png ~/.local/share/icons/hicolor/256x256/apps/quarry.png
sed "s|^Exec=quarry|Exec=$HOME/.local/bin/quarry|" quarry.desktop > ~/.local/share/applications/quarry.desktop
echo "Installed. Start Quarry from your app menu, or run ~/.local/bin/quarry"
INSTALL
  chmod 755 "$STAGE/quarry" "$STAGE/install.sh"
  TGZ="$ROOT/dist/Quarry-$VERSION-linux-$ARCH.tar.gz"
  tar -C "$ROOT/dist/linux" -czf "$TGZ" "Quarry-$VERSION-linux-$ARCH"

  # Debian package, assembled with dpkg-deb inside the image.
  DEB_ROOT="$ROOT/dist/linux/deb-$ARCH"
  rm -rf "$DEB_ROOT"
  mkdir -p "$DEB_ROOT/DEBIAN" "$DEB_ROOT/usr/bin" "$DEB_ROOT/usr/share/applications" \
    "$DEB_ROOT/usr/share/icons/hicolor/256x256/apps"
  cp "$STAGE/quarry" "$DEB_ROOT/usr/bin/quarry"
  cp "$STAGE/quarry.desktop" "$DEB_ROOT/usr/share/applications/quarry.desktop"
  cp "$STAGE/quarry.png" "$DEB_ROOT/usr/share/icons/hicolor/256x256/apps/quarry.png"
  SIZE_KB="$(du -sk "$DEB_ROOT/usr" | cut -f1)"
  cat > "$DEB_ROOT/DEBIAN/control" <<CONTROL
Package: quarry
Version: $VERSION
Section: devel
Priority: optional
Architecture: $DEB_ARCH
Depends: libc6 (>= 2.36), libssl3 | libssl3t64, libegl1 | libvulkan1, libxkbcommon0, libxkbcommon-x11-0, libx11-6, libx11-xcb1, libxcursor1, libxrandr2, libxi6
Recommends: libegl-mesa0, mesa-vulkan-drivers, xdg-desktop-portal
Installed-Size: $SIZE_KB
Maintainer: Quarry
Description: Lightweight database manager for MySQL, PostgreSQL and SQLite
 Quarry is a lightweight desktop database manager written in Rust:
 connect, browse, query and edit your data.
CONTROL
  DEB="dist/quarry_${VERSION}_${DEB_ARCH}.deb"
  docker run --rm -v "$ROOT":/src -w /src "$IMAGE" \
    sh -c "chmod -R u+rwX,go+rX,go-w dist/linux/deb-$ARCH && dpkg-deb --root-owner-group --build dist/linux/deb-$ARCH $DEB >/dev/null"
done

step "Done"
for ARCH in $ARCHES; do
  case "$ARCH" in x86_64) DEB_ARCH=amd64 ;; aarch64) DEB_ARCH=arm64 ;; esac
  du -sh "$ROOT/dist/Quarry-$VERSION-linux-$ARCH.tar.gz" "$ROOT/dist/quarry_${VERSION}_${DEB_ARCH}.deb" | sed 's/^/  /'
done
