mod app;
mod config;
mod names;
mod process;
mod storage;

use anyhow::Result;
use clap::Parser;
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(version, about = "Manage a local collection of Rust playgrounds")]
struct Args {
    /// Use a custom playground root
    #[arg(long)]
    root: Option<PathBuf>,

    /// Initialize new playgrounds as separate Git repositories
    #[arg(long)]
    git_init: bool,

    /// Print commands before starting them
    #[arg(short, long)]
    verbose: bool,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let cwd = std::env::current_dir()?;
    config::ensure_clean_working_directory(&cwd)?;
    let editor = config::current_editor().map_err(anyhow::Error::msg)?;
    let root = config::playground_root(args.root)?;
    let store = storage::Store::initialize(root)?;
    let mut settings = config::load(&store.config_path)?;
    settings.git_init |= args.git_init;
    app::run(store, settings, editor, args.verbose)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_detection_uses_term_program_with_legacy_zed_fallback() {
        assert_eq!(
            config::detect_editor(Some("zed"), None, None),
            Some(config::Editor::Zed)
        );
        assert_eq!(
            config::detect_editor(Some("vscode"), None, None),
            Some(config::Editor::VsCode)
        );
        assert_eq!(
            config::detect_editor(None, Some("cli"), Some("true")),
            Some(config::Editor::Zed)
        );
        assert_eq!(config::detect_editor(None, Some("cli"), None), None);
        assert_eq!(config::detect_editor(Some("other"), None, None), None);
        assert_eq!(
            config::detect_editor(Some("other"), Some("cli"), Some("true")),
            Some(config::Editor::Zed)
        );
    }
}
