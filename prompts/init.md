Build a Rust terminal application named `cargo-garden` for macOS and Linux. Windows is not supported for now. It should provide an offline collection of Rust playgrounds, similar in spirit to the online Rust Playground, with each playground stored locally. Current editor support is Zed only; VS Code support is deferred.

## Application interface

Require `ZED_ENVIRONMENT=cli` and `ZED_TERM=true` at startup; otherwise exit with actionable guidance to start cargo-garden in Zed's integrated terminal. Stay in the current Zed session; never start another editor session.

When launched, show a polished, interactive terminal UI with a searchable, navigable playground menu. Use Ratatui for the TUI and Crossterm for terminal input and control. The menu must support:

- Up/down arrow keys to navigate the playground list and Enter to select/open a playground
- A search input to filter playgrounds by name
- A keyboard shortcut to create a new playground
- A keyboard shortcut to rename the selected playground
- A keyboard shortcut to delete the selected playground

Show the available keyboard shortcuts in the UI. Ask for confirmation before deleting a playground. The main flow is: start at the menu, prepare the selected or newly created playground, open its binary entry point in the current Zed session, start the runner, then return to the menu when the runner command stops. If the runner is disabled, return to the menu after opening the source file.

## Playground names

When creating a playground, let the user provide an optional name. If they leave it blank, generate a memorable name in the style of `graceful-kitty` or `aggressive-banana`. Names must be unique among existing playgrounds. Use word lists with plenty of developer- and technology-related terms, while keeping generated names readable and fun.

## Storage and configuration

The default playground root is `./playgrounds/` relative to the current working directory. Call this directory the **playground root**. Store playgrounds at:

`<playground-root>/<playground-name>`

Store the configuration file at:

`<playground-root>/config.jsonc`

At startup, create the playground root and the configuration file if they do not already exist. The configuration file must include comments explaining the runner property and its supported values. Preserve comments when saving changes to the configuration file. Do not migrate data from previous default locations.

Support the command-line option `--root <dir>` to override the playground root. This is intended for development and testing. Never use the default playground root during development or tests; use a temporary or explicitly supplied root instead.

The configuration has a `runner` property. If omitted, use `"auto"`. If `null`, do not start a runner. Otherwise, the value names a runner from the merged built-in and user-defined runner list. The optional `runners` object maps names to objects with a `command` string; user entries override built-ins with matching names. Built-ins are `bacon` (`bacon run`) and `watchexec` (`watchexec -r --project-origin $PLAYGROUND_LOCATION -- cargo run`). In `"auto"` mode, check for Bacon first and Watchexec second, then use the selected runner's command from the merged list. In runner command arguments, expand `$PLAYGROUND_LOCATION` and `${PLAYGROUND_LOCATION}` to the selected playground's absolute path without splitting paths that contain spaces. It also has an optional boolean `gitInit`, defaulting to `false`; when true, initialize each new playground as an independent Git repository. A `--git-init` CLI flag enables this for a single launch.

Because omitted JSON properties represent the `"auto"` behavior, document this clearly in the config comments.

## Creating and opening playgrounds

When the user creates a playground, use Cargo to create a new Rust project at its playground path. Creating a playground should then follow the same open flow as selecting an existing one.

Set `PLAYGROUND_LOCATION` to the selected playground’s absolute path for Zed and runner processes. Print short, helpful status messages during each step, such as “Creating playground…” or “Opening source file…”.

## Editor behavior

Prefer `<project>/src/main.rs`. If it is missing, scan Rust source files in the project (excluding `.git/` and `target/`) for a top-level `main` function. If no entry point is found, show a clear error. Open the resolved file with `zed -e <path-to-main>` so it appears in the current session. If the `zed` CLI is unavailable, show actionable guidance.

## Runner behavior

- If `runner` is `null`, do not start a runner.
- If `runner` is `"auto"`, check whether `bacon` is available, then `watchexec`; run the selected command from the merged runner list.
- If neither built-in is available, report this clearly and return to the playground menu without crashing.
- If `runner` is a name, run the matching command from the merged runner list with `PLAYGROUND_LOCATION` set in its environment.

When the runner exits, return to the playground selection menu. Handle command failures and missing executables gracefully, with useful error messages.

## General requirements

Use idiomatic Rust and appropriate libraries for a polished interactive terminal experience. Handle errors without losing the user’s work. Include tests for configuration handling, name generation and uniqueness, root overrides, and playground management.
