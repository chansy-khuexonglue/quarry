# Architecture

Quarry is a Cargo workspace with two crates and a strict one-way dependency:

```
quarry-app  ──depends on──▶  quarry-core
(egui UI)                    (no UI code)
```

`quarry-core` must never depend on egui/eframe, so it can back other
front-ends (CLI, TUI, server) and be tested without a window.

## Layout

```
db-app/
├── Cargo.toml                 # workspace: members, shared deps, release profile
├── rustfmt.toml
├── docs/ARCHITECTURE.md
└── crates/
    ├── quarry-core/           # engine (library)
    │   ├── src/
    │   │   ├── lib.rs         # public API re-exports
    │   │   ├── config.rs      # ConnectionConfig, DbKind, AppConfig (JSON persistence)
    │   │   ├── model.rs       # ResultSet, TableRef, ColumnInfo, TableInfo, Cell
    │   │   ├── dialect.rs     # quoting & name qualification per SQL dialect
    │   │   ├── driver.rs      # `Driver` trait, connect(), shared helpers
    │   │   ├── drivers/       # one module per backend
    │   │   │   ├── sqlite.rs
    │   │   │   ├── postgres.rs
    │   │   │   └── mysql.rs
    │   │   ├── worker.rs      # one background thread per connection
    │   │   ├── changes.rs     # ChangeSet: grid edits → UPDATE/INSERT/DELETE
    │   │   ├── ddl.rs         # CREATE/ALTER/RENAME/DUPLICATE tables, databases, schemas
    │   │   └── completion.rs  # SQL autocompletion engine
    │   └── tests/             # integration tests (real databases)
    │       ├── common/mod.rs
    │       ├── drivers.rs
    │       └── changes.rs
    └── quarry-app/            # desktop app (binary `quarry`)
        └── src/
            ├── main.rs
            ├── dev.rs         # env-var driven demo/screenshot helpers
            ├── app/           # the `DbApp` window
            │   ├── mod.rs     # state + frame loop (eframe::App)
            │   ├── actions.rs # applies `Action`s (open tab, connect, …)
            │   ├── layout.rs  # top bar, tab strip, welcome, status bar
            │   ├── dialogs.rs # wires dialogs to app state
            │   └── dev.rs     # demo setup & screenshot capture
            ├── state/         # UI-side session state
            │   ├── mod.rs     # Session: connections, request routing
            │   ├── tree.rs    # lazy object tree (Lazy, DbNode, ConnState)
            │   └── action.rs  # Action, Target, Slot, TableMode
            └── ui/
                ├── theme/     # palette, fonts, styled widgets
                ├── components/# grid, SQL editor (reusable)
                ├── sidebar/   # connection tree
                ├── tabs/      # workspace tabs
                │   ├── query/     # SQL editor + autocomplete popup
                │   ├── design.rs  # table designer (create / alter)
                │   └── table/ # mod.rs + data / structure / ddl views
                └── dialogs/   # connection editor, object dialogs, confirm modal
```

## Data flow

```
 UI widget ──push──▶ Action ──apply──▶ Session::request ──channel──▶ Worker thread
                                                                        │ Driver
 Tab::on_event ◀──TabEvent── Session::poll ◀──channel── Response ◀──────┘
```

1. Rendering code never mutates global state directly. It pushes
   `Action`s, which `app/actions.rs` applies after the frame.
2. Database work is a `Request` sent to the connection's `Worker`. Each
   request carries a `Target` that says where the reply should go: a tree node
   or a tab slot.
3. `Session::poll` drains replies each frame. Tree replies update the
   sidebar, and tab replies are dispatched to the tab's `on_event`.

## Extending

**Add a database backend**
1. Add a variant to `DbKind` (`core/src/config.rs`) and a `Dialect` if
   quoting differs (`core/src/dialect.rs`).
2. Create `core/src/drivers/<name>.rs` implementing `Driver`.
3. Register it in `connect()` (`core/src/driver.rs`).
4. Add an `exercise` test in `core/tests/drivers.rs`.
5. Give it an icon and color in `app/src/ui/theme/mod.rs`.

**Add a tab type**
1. Create `app/src/ui/tabs/<name>.rs` (or a folder for multi-view tabs)
   with `title()`, `is_busy()`, `ui()` and `on_event()`.
2. Add a `TabKind` variant in `ui/tabs/mod.rs`.
3. Open it from an `Action` in `app/actions.rs`, and render it in `app/mod.rs`.

**Add a request type**
1. Add `Request`/`Reply` variants in `core/src/worker.rs` and handle them
   in `handle()`. Add a `Driver` method if the request needs one.
2. Route the reply with a `Target`/`Slot` in `app/src/state/action.rs`.

## Conventions

- Run `cargo fmt --all`, then `cargo clippy --workspace --all-targets`. Both
  should come back clean.
- Keep logic that doesn't need egui in `quarry-core`, where it can be tested.
- Use the styled widgets in `ui/theme` instead of ad-hoc colors, and Phosphor icons
  (`theme::ic::*`) instead of emoji.
