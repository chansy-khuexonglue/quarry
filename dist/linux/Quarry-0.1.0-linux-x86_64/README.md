# Quarry

A lightweight database manager written in Rust (egui/eframe).
Dig into your data: connect, browse, query and edit.
Supports **MySQL / MariaDB**, **PostgreSQL** and **SQLite**.

<p align="center"><img src="assets/icon/quarry-256.png" width="128" alt="Quarry icon"></p>

<p align="center"><img src="docs/promo/01-hero.png" alt="Quarry: query editor with results"></p>

More images: [`docs/promo`](docs/promo) (promo images) and
[`docs/screenshots`](docs/screenshots) (plain app screenshots, dark and light).

## Install

The build scripts below put everything in `dist/`. Pick the file for your system:

| System | File | How to install |
|---|---|---|
| macOS (Apple silicon) | `Quarry-<version>-arm64.dmg` | Open the DMG and drag **Quarry** onto **Applications** |
| Windows 10/11 (64-bit) | `Quarry-<version>-windows-x64-setup.exe` | Run the installer (no admin rights needed) |
| Windows, portable | `Quarry-<version>-windows-x64.zip` | Unzip anywhere and run `Quarry\Quarry.exe` |
| Debian / Ubuntu | `quarry_<version>_amd64.deb` or `…_arm64.deb` | `sudo apt install ./quarry_<version>_amd64.deb` |
| Other Linux | `Quarry-<version>-linux-x86_64.tar.gz` or `…-aarch64.tar.gz` | Unpack, then run `./install.sh` (or just `./quarry`) |

### macOS

1. Open `Quarry-<version>-arm64.dmg` and drag **Quarry** onto the **Applications** folder.
2. Start Quarry from Launchpad or Spotlight.
3. Builds without a Developer ID signature show *"Quarry cannot be opened because the developer
   cannot be verified"* on other Macs. Right-click **Quarry** in Applications → **Open** → **Open**
   once, or run `xattr -dr com.apple.quarantine /Applications/Quarry.app`.

To update, quit Quarry and drag the new version over the old one. To uninstall, move
`/Applications/Quarry.app` to the Trash.

### Windows

1. Run `Quarry-<version>-windows-x64-setup.exe`. It installs for the current user into
   `%LOCALAPPDATA%\Programs\Quarry` and adds Start-menu and desktop shortcuts.
2. The installer is not code-signed, so SmartScreen may say *"Windows protected your PC"*:
   click **More info** → **Run anyway**.

Prefer no installer? Unzip `Quarry-<version>-windows-x64.zip` and run `Quarry\Quarry.exe`.
To uninstall, use **Settings → Apps → Quarry → Uninstall** (or delete the unzipped folder).

### Linux

Debian / Ubuntu (pick `amd64` or `arm64` to match your machine, see `dpkg --print-architecture`):

```sh
sudo apt install ./quarry_<version>_amd64.deb   # installs dependencies too
quarry                                          # or start it from the app menu
sudo apt remove quarry                          # uninstall
```

Any other distribution (x86_64 or aarch64, see `uname -m`):

```sh
tar xzf Quarry-<version>-linux-x86_64.tar.gz
cd Quarry-<version>-linux-x86_64
./install.sh        # copies to ~/.local/bin and adds a menu entry; or run ./quarry directly
```

To uninstall the tarball version, delete `~/.local/bin/quarry`,
`~/.local/share/applications/quarry.desktop` and
`~/.local/share/icons/hicolor/256x256/apps/quarry.png`.

Linux needs glibc 2.36 or newer (Debian 12, Ubuntu 22.10+, Fedora 37+), OpenSSL 3, a Vulkan or
OpenGL (EGL) graphics driver and an X11 or Wayland desktop; desktop installs already have these, and
the `.deb` pulls in any that are missing. On a minimal system using the tarball, install
`libxkbcommon-x11-0 libxcursor1 libxrandr2 libxi6 libegl1` (Debian/Ubuntu names) first. File dialogs (Open/Save SQL, Export CSV) use the XDG desktop portal
(`xdg-desktop-portal`, installed on most desktops).

Your connections and saved queries are kept when you update or uninstall. They live in
`~/Library/Application Support/quarry` (macOS), `%APPDATA%\quarry` (Windows) or
`~/.config/quarry` (Linux).

## Run from source

```sh
cargo run --release
```

## Build the macOS app

```sh
scripts/build-macos.sh               # → dist/Quarry.app and dist/Quarry-<version>-<arch>.dmg
UNIVERSAL=1 scripts/build-macos.sh   # arm64 + x86_64 (needs both Rust targets installed)
SIGN_ID="Developer ID Application: …" scripts/build-macos.sh   # sign with your certificate
```

The script builds a release binary, generates `Quarry.icns` from `assets/icon/quarry-1024.png`,
assembles the `.app` bundle with its `Info.plist`, signs it and packages a drag-to-Applications DMG.
Without `SIGN_ID` the app is ad-hoc signed: it runs on the Mac that built it, but other Macs will show
a Gatekeeper warning (right-click → Open) until it is signed with a Developer ID and notarized.

## Build for Windows

```sh
scripts/build-windows.sh   # → dist/Quarry-<version>-windows-x64.zip and …-setup.exe
```

Cross-compiles for 64-bit Windows inside Docker (only Docker is needed on the host) using the
MinGW-w64 toolchain, embeds the icon and version info into `Quarry.exe`, and produces a portable
zip plus an NSIS installer (per-user install, Start-menu and desktop shortcuts, uninstaller).
The executable is not code-signed, so SmartScreen warns on first launch
(More info → Run anyway) until it is signed with a code-signing certificate.

## Build for Linux

```sh
scripts/build-linux.sh                  # x86_64 and arm64
ARCHES=x86_64 scripts/build-linux.sh    # one architecture
```

Builds inside Docker (only Docker is needed on the host): the architecture matching the Docker host
builds natively, the other is cross-compiled. For each architecture it produces
`dist/Quarry-<version>-linux-<arch>.tar.gz` (portable: unpack and run `./quarry`, or `./install.sh`
to add it to the app menu for the current user) and `dist/quarry_<version>_<arch>.deb`
(`sudo apt install ./quarry_….deb`). Needs glibc 2.36+ (Debian 12, Ubuntu 22.10 or newer),
OpenSSL 3, a Vulkan or OpenGL (EGL) driver and X11 or Wayland; file dialogs use the XDG desktop portal.

The icon is drawn by `assets/icon/generate_icon.py` (needs Pillow); edit it and re-run to change the artwork.

## Features

- **Connection manager**: create, edit, duplicate, delete and test connections (SSL optional).
  Saved to `~/Library/Application Support/quarry/connections.json` (macOS) with 0600 permissions.
- **Object tree**: connections → databases → schemas (Postgres) → tables / views, loaded lazily.
  **Table search** (⌘P): filters tables/views across all saved connections and their databases
  (connecting as needed; MySQL system databases skipped). Several words match in any order
  (`cust ord` → `customer_orders`); matching branches open and matches are highlighted.
  Enter opens the first match, Esc clears.
- **Autocomplete**: context-aware suggestions while typing: keywords, functions, tables/views
  (after `FROM`/`JOIN`/…), and columns of the tables in the statement, including `alias.` lookups.
  `WITH` queries (CTEs) are understood: their names and output columns are suggested too. Nothing pops
  up while you type a new name (`… AS name`, `WITH name`) or a `@variable`.
  ↑/↓ to choose, Enter/Tab to insert, Esc to close, Ctrl+Space to open manually.
- **Query editor**: SQL syntax highlighting, VS Code-style line numbers with the current line highlighted, ⌘/ (Ctrl+/) to comment / uncomment lines, multiple statements with one result tab per result set,
  run the selection only, ⌘/Ctrl+Enter or F5 to run, open/save `.sql` files, export results to CSV.
- **Collections** (Postman-style saved queries): collections hold nested folders and queries.
  ⌘/Ctrl+S saves a query tab: the first time a dialog asks for a name and lets you browse to a
  collection / folder (or create one right there); after that ⌘S saves in place, ⌘⇧S is Save As.
  Tabs with unsaved edits show a dot. In the sidebar's **Collections** section, click a query to open it;
  each row's `⋯` menu (or right-click) has Add Query, Add Folder, Rename, Duplicate and Delete.
  Stored as plain files: `~/Library/Application Support/quarry/queries/<Collection>/<Folder>/<name>.sql` (macOS).
- **VS Code–style layout**: activity bar (Explorer, Search, Chat, New Query), a side bar that
  ⌘/Ctrl+B hides, a search box in the title bar (⌘/Ctrl+P), flat editor tabs and a status bar.
  Colors follow VS Code's Dark Modern / Light Modern themes.
- **AI assistant** (Claude): the **Chat** side bar on the right (✦ in the activity or title bar, ⌘/Ctrl+I)
  works with the active query tab's connection and SQL. Describe what you need and Claude writes SQL for that database's dialect,
  using its real tables and columns; ask it to explain, speed up or fix the query in the editor.
  SQL in replies has **Replace**, **Insert**, **Copy** and, for read-only queries, **Run** buttons;
  failed queries get a **Fix with AI** button. Add an Anthropic API key in **File → AI Settings…**
  (or set `ANTHROPIC_API_KEY`), and pick the model and effort there. Quarry sends your message, the
  editor SQL and table/column names and types, never row data. `ANTHROPIC_BASE_URL` points it at a gateway.
- **Table viewer**: paging (50–1000 rows), `WHERE` filter, click a header to sort,
  inline editing (double-click a cell), set NULL, add/delete rows, then **Save** to apply all
  changes in one transaction. "Preview SQL" shows the generated statements.
  Editing needs a primary key; without one the table is read-only.
- **Structure** and **DDL** views.
- **Object management** (right-click in the sidebar):
  - **New Database** (MySQL: character set/collation; Postgres: owner), **Drop Database**
  - **New Schema** / **Drop Schema** (Postgres)
  - **New Table** and **Design Table** in a table designer: name, type (with common-type picker),
    Not Null, Primary Key, Auto Increment, Default; add/insert/delete/reorder columns, live SQL preview.
    Existing tables get the right `ALTER TABLE` statements per database (SQLite: add/rename/drop columns).
  - **Rename**, **Duplicate** (structure only or with data), **Empty** and **Drop** tables; **New View** from a template.
- Every connection runs on its own background thread, so the UI stays responsive.
- Dark/light theme.

## Project structure

A Cargo workspace with a UI-independent engine and a desktop front-end:

| Crate | Purpose |
|---|---|
| `crates/quarry-core` | Connection settings, the `Driver` trait with SQLite/Postgres/MySQL backends, background workers, and `ChangeSet` (grid edits → SQL). No UI dependencies. |
| `crates/quarry-app` | The egui desktop app (binary `quarry`): app shell, session state, theme, sidebar, tabs and dialogs. |

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the full layout, how data flows between them, and how to add a backend or tab type.

## Tests

```sh
cargo test --workspace                       # SQLite only
QUARRY_TEST_PG=127.0.0.1:5432:postgres:pw:postgres \
QUARRY_TEST_MYSQL=127.0.0.1:3306:root:pw:testdb \
cargo test --workspace -- --test-threads=1   # also Postgres and MySQL
cargo clippy --workspace --all-targets       # lint (should be clean)
```
