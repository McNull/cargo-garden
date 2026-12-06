# Using cargo-garden

`cargo-garden` keeps independent Rust binary projects in a local collection. It
supports Zed and VS Code and must be launched from the corresponding integrated
terminal. It supports macOS and Linux; Windows is not currently supported.

## Start the application

Run `cargo-garden` from a Zed or VS Code integrated terminal to open the
interactive menu. Startup detects Zed via `TERM_PROGRAM=zed` and VS Code via
`TERM_PROGRAM=vscode`. For compatibility, Zed is also recognized when both
`ZED_ENVIRONMENT=cli` and `ZED_TERM=true`; otherwise the application exits with
a message explaining how to launch it correctly. Pass `--root <dir>` to use a
different playground root, for example while developing or testing:

The current working directory must not contain a `Cargo.toml`: nested
playgrounds are not yet supported, so start cargo-garden from a clean directory.
This check applies even when `--root` is supplied; `--root` changes the data
directory but does not change the startup directory requirement.

```sh
cargo run --manifest-path project/Cargo.toml -- --root ./playgrounds
```

Use `--verbose` (or `-v`) to print the editor command to the terminal when it
is started:

```sh
cargo-garden --verbose
```

The default root is `./playgrounds/`, relative to the current working directory.
It contains `config.jsonc` and each playground directory directly, such as
`./playgrounds/<name>/`. `--root` overrides this data root. Existing data in
older default locations is not migrated.

The playgrounds screen is the main screen. Its footer shows `↑/↓` to navigate,
`/` to search, `n` to create, `?` for screen-specific help, `m` to open the menu,
and `q` to quit. The help popup also lists `enter` to open, `r` to rename,
`D` (Shift+d) to duplicate, and `d` to delete after confirmation. Creating a
playground adds it to the list and selects it without opening the editor or
starting the runner; press Enter when you are ready to open it. When creating,
leave the name blank to generate a unique readable name. Screens opened from the
menu return to the playgrounds screen when closed.

Press `m` to open the menu: choose **playgrounds**, **select runner**,
or **quit**. Select runner offers `auto`, disabled, and each configured runner
by name, marking the active choice with `*`. Use `n` to add a runner, `e` to
edit a selected runner, `D` (Shift+d) to duplicate it, and `d` to remove a
selected custom runner. The runners footer keeps the duplicate action in help
instead of listing it among the shortcuts. Built-ins open directly in command editing, and cannot
be removed.
Choosing `auto`, disabled, or a named runner immediately saves the selection in
`config.jsonc`. Built-in runners (`bacon` and `watchexec`) may be edited as
overrides but cannot be removed; deleting an override restores the built-in
command. Each screen has a `?` help popup with its own keybindings.

## Editor and runner behavior

On first launch, cargo-garden creates `config.jsonc` with comments and an example
custom runner definition. The `runner` setting names a runner, defaults to
`"auto"` when omitted, and accepts `null` to disable running. The built-in
`bacon` runner invokes `bacon run` (rather than Bacon's default check job), and
the built-in `watchexec` runner watches the selected project and invokes
`cargo run`. In `"auto"` mode, cargo-garden checks for Bacon first, then
Watchexec. User-defined runners in the optional `runners` object are merged with
the built-ins and override built-ins with matching names. The editor is selected
automatically from the integrated terminal environment.

New playgrounds do not get their own Git repository by default. Set `gitInit`
to `true` in `config.jsonc`, or pass `--git-init` when starting cargo-garden, to
initialize each new playground as an independent Git repository. The CLI flag
enables this for the current launch even when the config setting is false.

When a project is opened, cargo-garden prefers `<project>/src/main.rs`. If that
file is missing, it searches the project tree for a Rust source file containing
a top-level `main` function (skipping `.git/` and `target/`). It runs
`zed -e <path-to-main>` in Zed or `code --reuse-window <path-to-main>` in VS Code
to open the file in the existing editor session. Ensure the selected editor's
CLI is available in the integrated terminal environment. `TERM_PROGRAM` is a
terminal convention, not a formal cross-editor standard; the legacy Zed markers
are also accepted when `TERM_PROGRAM` is unavailable.

Runner definitions use command strings split into an executable and arguments using
shell-like quoting, but **are not run through a shell**. Pipes, redirects, and
command substitution are not available. In runner command arguments only,
`$PLAYGROUND_LOCATION` and `${PLAYGROUND_LOCATION}` are replaced with the
selected playground's absolute path. The replacement stays within its argument,
including when the path contains spaces. For example, this uses `watchexec` to
watch the selected project:

```json5
{
  runner: "watchexec",
  runners: {
    watchexec: {
      command: "watchexec -r --project-origin $PLAYGROUND_LOCATION -- cargo run",
    },
    release: { command: "cargo run --release" },
  },
}
```

The editor and runner processes also receive `PLAYGROUND_LOCATION` set to the
selected playground's absolute path and start with that playground as their
working directory. Editor launch is asynchronous. A configured runner is run in
the foreground, and the menu returns after it exits. Set `runner` to `null` to
return immediately after opening the source file.

## Develop and test

The application source and Cargo manifest are in `./project`. From the repository
root, use `./playgrounds` as the explicit development data root rather than the
application's implicit default. Tests use temporary directories. For manual
checks, provide the development root explicitly:

```sh
cargo run --manifest-path project/Cargo.toml -- --root ./playgrounds
cargo run --manifest-path project/Cargo.toml -- --root ./playgrounds --git-init
cargo test --manifest-path project/Cargo.toml
```
