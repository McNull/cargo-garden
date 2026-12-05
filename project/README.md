# cargo-garden

An offline collection of local Rust playgrounds for macOS and Linux, currently
integrated with Zed. Run `cargo-garden` from Zed's terminal to browse, create,
open, rename, and delete projects. See
[`docs/usage.md`](../docs/usage.md) for keyboard shortcuts, storage locations, and
runner configuration.

From the repository root, run the app with the repository's development playground
root: `cargo run --manifest-path project/Cargo.toml -- --root ./playgrounds`.
