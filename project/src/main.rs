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
    if let Err(message) = config::zed_environment_error() {
        anyhow::bail!(message);
    }
    let root = config::playground_root(args.root)?;
    let store = storage::Store::initialize(root)?;
    let mut settings = config::load(&store.config_path)?;
    settings.git_init |= args.git_init;
    app::run(store, settings, args.verbose)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zed_environment_requires_both_markers() {
        assert!(config::zed_environment_is_valid(Some("cli"), Some("true")));
        assert!(!config::zed_environment_is_valid(Some("cli"), None));
        assert!(!config::zed_environment_is_valid(None, Some("true")));
        assert!(!config::zed_environment_is_valid(
            Some("other"),
            Some("true")
        ));
        assert!(!config::zed_environment_is_valid(
            Some("cli"),
            Some("false")
        ));
    }
}
