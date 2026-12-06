# 🌱 cargo-garden

Tiny garden. Many Rust experiments. No internet needed. Brain stay peaceful.

`cargo-garden` keeps little Rust projects together so you can browse, make, open,
rename, or delete them from one friendly terminal menu. Works on macOS and Linux,
inside Zed or VS Code terminal.

## Plant it

After v0.1.0 is published:

```sh
cargo install cargo-garden
```

## Use it

Open Zed or VS Code terminal. Go to a directory with no `Cargo.toml`—nesting
gardens confuse the tool. Then:

```sh
cargo-garden
```

Arrow keys move. Enter opens. `/` searches. `n` makes a project. `r` renames.
`d` deletes after asking first. `q` quits. Very advanced cave technology.

Projects grow in `./playgrounds/`. Use `--root <dir>` to choose another garden.
Editor opens the project in the current session. Optional named runners include
Bacon and Watchexec; see the
[usage guide](https://github.com/McNull/cargo-garden/blob/main/docs/usage.md)
for the knobs and other details.

## Grow from source

From this repository's root:

```sh
cargo run --manifest-path project/Cargo.toml -- --root ./playgrounds
cargo test --manifest-path project/Cargo.toml
```
