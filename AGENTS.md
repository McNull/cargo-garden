# Agent guidance

## Project context

`cargo-garden` is a Rust terminal application for macOS and Linux that manages a local, offline collection of Rust playground projects. The product requirements and intended behavior are summarized in [`PROJECT_BRIEF.md`](PROJECT_BRIEF.md), with the original initialization prompt at [`prompts/init.md`](prompts/init.md).

Application source and its Cargo manifest live in `./project`. Use `./playgrounds` as the explicitly supplied playground root for development from the repository root; do not use the app's implicit default root in development or tests.

## Documentation is a living structure

- Keep project documentation in `./docs` (except for repository-level entry points such as this file and `PROJECT_BRIEF.md`).
- Treat `./docs` as a living structure, not a one-time snapshot. As the project evolves, maintain and extend its organization and content so it remains useful and accurate.
- Read relevant information in `./docs` before starting work. Update or add documentation there when a change affects documented behavior, architecture, development workflows, or decisions.
- Keep documentation consistent with the implementation; do not leave obsolete guidance behind when behavior changes.

## Development expectations

- Use idiomatic Rust and follow the existing project structure and conventions.
- Write code so it is testable, and test the code you change. Add or update automated tests for behavior and bug fixes where appropriate.
- Before wrapping up, run the relevant tests; run the full test suite when practical. Report any checks that could not be run and why.
- Do not use the default playground root for development or tests. Use a temporary directory or an explicitly supplied `--root` (the repository's `./playgrounds` directory is the standard development root).
- Preserve users' playground data and configuration. Handle errors gracefully and provide actionable messages.
- Keep supported-platform assumptions explicit: macOS and Linux are supported; Windows is not currently supported.

## Compatibility policy

- Until cargo-garden reaches version `1.0.0`, backwards compatibility is not required.
- Do not add migrations for old configuration or data formats. The current implementation and its documented behavior are the source of truth.
