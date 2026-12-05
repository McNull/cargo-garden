# Project brief: cargo-garden

## Purpose

Build `cargo-garden`, a polished terminal application for macOS and Linux that provides an offline collection of local Rust playgrounds. It should make it easy to browse, create, open, rename, and delete playgrounds, then optionally run them. The application currently supports Zed only and must be launched from a Zed integrated terminal. VS Code support is planned for a later phase.

## Product experience

- Present an interactive, searchable playground menu built with Ratatui; use Crossterm for terminal input and control.
- Support up/down navigation, Enter to open the selected playground, search by name, and shortcuts to create, rename, and delete playgrounds.
- Show available shortcuts in the interface and require confirmation before deleting a playground.
- Provide concise status messages during operations and helpful, actionable errors without losing user work.
- At startup, require `ZED_ENVIRONMENT=cli` and `ZED_TERM=true`; otherwise exit with guidance to launch cargo-garden from a Zed terminal.
- Stay in the current Zed session throughout the flow. Never launch a new editor session.
- Follow the main flow: select or create a playground, prepare it, open its Rust binary entry point in the current Zed session, start the runner if enabled, and return to the menu when the runner stops. If the runner is disabled, return to the menu after opening the file.

## Playground names and lifecycle

- Create new playgrounds as Rust projects using Cargo.
- Let users supply an optional name. If omitted, generate a memorable, readable name in a style such as `graceful-kitty` or `aggressive-banana`, using ample developer- and technology-related words.
- Ensure names are unique among existing playgrounds.
- Support opening, renaming, and confirmed deletion of playgrounds.
- Set `PLAYGROUND_LOCATION` to the selected playground's absolute path for Zed and runner processes.

## Storage and configuration

By default, the **playground root** is `./playgrounds/` relative to the current working directory. `--root <dir>` overrides it. The root contains `config.jsonc` and projects at `<root>/<playground-name>`; create the root and configuration file at startup if missing. The default root is the data root itself, not a parent requiring another `playgrounds/` level. Existing data in older default locations is not migrated.

The JSONC configuration supports these properties:

- `runner`: omitted means `"auto"`; `null` disables starting a runner; any other value is the runner command to run.
- `gitInit`: omitted or `false` creates playgrounds without Git metadata; `true` initializes each new playground as an independent Git repository. The `--git-init` CLI flag also enables it for that launch.

Include comments in the generated configuration explaining the runner property, supported values, and the fact that omitted means `"auto"`, as well as the `gitInit` setting. Preserve comments when saving configuration changes. Editor choice is not configurable in this phase.

The `--root <dir>` option overrides the playground root, primarily for development and testing. Never use the default playground root during development or tests; use a temporary or explicitly supplied root.

## Editor and runner behavior

### Zed

- Launch the Zed CLI as `zed -e <path-to-main>` so the file opens in the existing session.
- Prefer `<project>/src/main.rs`. If it does not exist, recursively search the project for a Rust source file declaring a `main` entry point.
- If no binary entry point can be found, report a clear error and do not launch Zed.
- If `zed` is unavailable, report an actionable error.
- The editor process receives `PLAYGROUND_LOCATION` set to the selected playground's absolute path.

### Runner

- `null`: do not start a runner.
- `"auto"`: use `bacon run` to run the project if `bacon` is available (not
  Bacon's default check job).
- If Bacon is unavailable, report this clearly and return to the menu without crashing.
- Any other value: run the configured command with `PLAYGROUND_LOCATION` set in its environment.
- Return to the playground menu after the runner exits. Handle command failures and missing executables gracefully.

## Quality and scope

- Use idiomatic Rust and appropriate libraries for a polished terminal experience.
- Code must be testable and tested. Include tests for configuration handling, generated-name uniqueness, root overrides, and playground management.
- Do not lose user work when operations fail; provide useful status and error messages.
- Current editor support is Zed only. VS Code support is deferred to a future phase.
- Supported platforms are macOS and Linux. Windows is out of scope for now.
