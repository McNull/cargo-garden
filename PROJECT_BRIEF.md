# Project brief: cargo-garden

## Purpose

Build `cargo-garden`, a polished terminal application for macOS and Linux that provides an offline collection of local Rust playgrounds. It should make it easy to browse, create, open, rename, and delete playgrounds, then optionally run them. The application supports Zed and VS Code and must be launched from the corresponding integrated terminal, detected using `TERM_PROGRAM=zed` or `TERM_PROGRAM=vscode` (with the legacy Zed markers accepted as a fallback).

## Product experience

- Present an interactive, searchable playground screen built with Ratatui; it is the main screen shown at startup. Use Crossterm for terminal input and control.
- Support up/down navigation, Enter to open the selected playground, search by name, and shortcuts to create, rename, and delete playgrounds. Creating a playground only adds it to the list and selects it; the editor and runner start only when the user opens it.
- Provide an `m` menu overlay with entries for playgrounds, select runner, and quit. The select-runner screen also provides runner creation, editing, and deletion, and returns to the playgrounds screen when closed.
- Show concise, screen-specific shortcuts in each footer and a `?` help popup listing the active screen's keybindings. Require confirmation before deleting a playground.
- Provide concise status messages during operations and helpful, actionable errors without losing user work.
- At startup, require `TERM_PROGRAM=zed` or `TERM_PROGRAM=vscode`; accept `ZED_ENVIRONMENT=cli` and `ZED_TERM=true` as a legacy Zed fallback. Otherwise exit with guidance to launch cargo-garden from a supported editor's integrated terminal.
- Stay in the current editor session throughout the flow. Never launch a new editor session.
- Follow the main flow: select or create a playground, then explicitly open it to open its Rust binary entry point in the current editor session and start the runner if enabled. Return to the menu when the runner stops. If the runner is disabled, return to the menu after opening the file.

## Playground names and lifecycle

- Create new playgrounds as Rust projects using Cargo.
- Let users supply an optional name. If omitted, generate a memorable, readable name in a style such as `graceful-kitty` or `aggressive-banana`, using ample developer- and technology-related words.
- Ensure names are unique among existing playgrounds.
- Support opening, renaming, duplication, and confirmed deletion of playgrounds. Duplication uses a new unique name, updates the Cargo package name, excludes build output and Git history, and creates a fresh Git repository when `gitInit` is enabled.
- Set `PLAYGROUND_LOCATION` to the selected playground's absolute path for Zed and runner processes.

## Storage and configuration

By default, the **playground root** is `./playgrounds/` relative to the current working directory. `--root <dir>` overrides it. The root contains `config.jsonc` and projects at `<root>/<playground-name>`; create the root and configuration file at startup if missing. The default root is the data root itself, not a parent requiring another `playgrounds/` level. Existing data in older default locations is not migrated.

The JSONC configuration supports these properties:

- `runner`: omitted means `"auto"`; `null` disables starting a runner; otherwise, the value names a runner from the merged built-in and user-defined runner list.
- `runners`: optional object mapping runner names to objects with a `command` string. User definitions merge with built-ins and override a built-in when names collide. Built-ins are `bacon` (`bacon run`) and `watchexec` (`watchexec -r --project-origin $PLAYGROUND_LOCATION -- cargo run`).
- `gitInit`: omitted or `false` creates playgrounds without Git metadata; `true` initializes each new playground as an independent Git repository. The `--git-init` CLI flag also enables it for that launch.

Include comments in the generated configuration explaining the runner property, supported values, and the fact that omitted means `"auto"`, with an example custom `runners` section and `PLAYGROUND_LOCATION` placeholder usage, as well as the `gitInit` setting. Preserve comments when saving configuration changes. Editor choice is detected from the integrated terminal environment and is not configurable.

The `--root <dir>` option overrides the playground root, primarily for development and testing. Never use the default playground root during development or tests; use a temporary or explicitly supplied root.

## Editor and runner behavior

### Editors

- Launch the Zed CLI as `zed -e <path-to-main>` or the VS Code CLI as `code --reuse-window <path-to-main>` so the file opens in the existing session.
- Prefer `<project>/src/main.rs`. If it does not exist, recursively search the project for a Rust source file declaring a `main` entry point.
- If no binary entry point can be found, report a clear error and do not launch an editor.
- If the selected editor CLI is unavailable, report an actionable error.
- The editor process receives `PLAYGROUND_LOCATION` set to the selected playground's absolute path.

### Runner

- `null`: do not start a runner.
- `"auto"`: check for Bacon first, then Watchexec, and run the matching command from the merged runner list. If neither is installed, report this and return to the menu without crashing.
- A runner name: run the matching command definition from the merged runner list.
- User-defined runners override built-ins with the same name.
- The TUI allows selecting the active runner and managing custom runner definitions. Built-ins can be overridden but cannot be removed; removing an override restores the built-in definition.
- In configured runner arguments, expand `$PLAYGROUND_LOCATION` and `${PLAYGROUND_LOCATION}` to the selected playground's absolute path without splitting the path into multiple arguments.
- Return to the playground menu after the runner exits. Handle command failures and missing executables gracefully.

## Quality and scope

- Use idiomatic Rust and appropriate libraries for a polished terminal experience.
- Code must be testable and tested. Include tests for configuration handling, generated-name uniqueness, root overrides, and playground management.
- Do not lose user work when operations fail; provide useful status and error messages.
- Supported editors are Zed and VS Code. Detect integrated terminals using `TERM_PROGRAM` (`zed` or `vscode`); accept the legacy Zed markers as a fallback.
- Supported platforms are macOS and Linux. Windows is out of scope for now.
