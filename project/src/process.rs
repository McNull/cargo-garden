use crate::config::{CommandSetting, Editor, Settings};
use anyhow::{Context, Result};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub fn open_playground(
    path: &Path,
    editor: Editor,
    settings: &Settings,
    verbose: bool,
) -> Result<Vec<String>> {
    let mut messages = Vec::new();
    let main_file = resolve_main_file(path)?;
    let (program, args) = editor_command(editor, &main_file);
    log_editor_command(program, &args, verbose);
    spawn_editor(program, &args, path, editor)?;
    messages.push(format!(
        "Opened {} in the current {} session.",
        main_file.display(),
        editor.name()
    ));
    if matches!(settings.runner, CommandSetting::Disabled) {
        return Ok(messages);
    }

    match &settings.runner {
        CommandSetting::Disabled => messages.push("Runner disabled in config.".to_owned()),
        CommandSetting::Auto if executable("bacon") => {
            run_blocking("bacon", &bacon_run_args(), path)?;
            messages.push("Runner finished.".to_owned());
        }
        CommandSetting::Auto => messages.push("Bacon is not installed. Install it with `cargo install bacon`, configure a runner, or set runner to null.".to_owned()),
        CommandSetting::Command(parts) => {
            if let Some((program, args)) = parts.split_first() {
                run_blocking(program, args, path)?;
                messages.push("Runner finished.".to_owned());
            }
        }
    }
    Ok(messages)
}

fn log_editor_command(program: &str, args: &[String], verbose: bool) {
    if verbose {
        eprintln!("Starting editor: {}", display_command(program, args));
    }
}

fn display_command(program: &str, args: &[String]) -> String {
    shell_words::join(std::iter::once(program.to_owned()).chain(args.iter().cloned()))
}

fn spawn_editor(program: &str, args: &[String], path: &Path, editor: Editor) -> Result<()> {
    Command::new(program).args(args).env("PLAYGROUND_LOCATION", path)
        .current_dir(path).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn().with_context(|| format!("Could not start {} using '{program}'. Ensure the editor CLI is available in this terminal", editor.name()))?;
    Ok(())
}

pub fn resolve_main_file(project: &Path) -> Result<PathBuf> {
    let preferred = project.join("src/main.rs");
    if preferred.is_file() {
        return preferred
            .canonicalize()
            .with_context(|| format!("Could not resolve {}", preferred.display()));
    }
    let mut candidates = Vec::new();
    collect_rust_files(project, &mut candidates)?;
    candidates.sort();
    for candidate in candidates {
        let Ok(source) = fs::read_to_string(&candidate) else {
            continue;
        };
        if syn::parse_file(&source).is_ok_and(|syntax| {
            syntax
                .items
                .iter()
                .any(|item| matches!(item, syn::Item::Fn(function) if function.sig.ident == "main"))
        }) {
            return candidate
                .canonicalize()
                .with_context(|| format!("Could not resolve {}", candidate.display()));
        }
    }
    anyhow::bail!(
        "Could not find a Rust main entry point in {}",
        project.display()
    )
}

fn collect_rust_files(directory: &Path, candidates: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(directory)
        .with_context(|| format!("Could not scan project directory {}", directory.display()))?
    {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            if matches!(entry.file_name().to_str(), Some(".git" | "target")) {
                continue;
            }
            collect_rust_files(&path, candidates)?;
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            candidates.push(path);
        }
    }
    Ok(())
}

fn editor_command(editor: Editor, main_file: &Path) -> (&'static str, Vec<String>) {
    match editor {
        Editor::Zed => (
            "zed",
            vec!["-e".to_owned(), main_file.display().to_string()],
        ),
        Editor::VsCode => (
            "code",
            vec!["--reuse-window".to_owned(), main_file.display().to_string()],
        ),
    }
}

fn run_blocking(program: &str, args: &[String], path: &Path) -> Result<()> {
    let status = Command::new(program).args(args).env("PLAYGROUND_LOCATION", path)
        .current_dir(path).status().with_context(|| format!("Could not start runner '{program}'. Check config.jsonc and ensure the command is installed"))?;
    if !status.success() {
        anyhow::bail!("Runner '{program}' exited with {status}");
    }
    Ok(())
}

fn bacon_run_args() -> Vec<String> {
    vec!["run".to_owned()]
}

fn executable(program: &str) -> bool {
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&paths).any(|dir| candidate_exists(&dir.join(program)))
}

fn candidate_exists(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::CommandSetting;

    #[test]
    fn executable_detection_uses_path() {
        assert!(executable("sh"));
        assert!(!executable("cargo-garden-definitely-not-a-command"));
    }

    #[test]
    fn automatic_bacon_runner_uses_run_job() {
        assert_eq!(bacon_run_args(), ["run"]);
    }

    #[test]
    fn runner_receives_absolute_playground_path_and_returns_to_caller() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().canonicalize().unwrap();
        let settings = Settings {
            runner: CommandSetting::Command(vec![
                "/bin/sh".into(),
                "-c".into(),
                "test \"$PLAYGROUND_LOCATION\" = \"$PWD\"".into(),
            ]),
            git_init: false,
        };
        // Exercise the runner independently of editor launch.
        let parts = match &settings.runner {
            CommandSetting::Command(parts) => parts,
            _ => unreachable!(),
        };
        run_blocking(&parts[0], &parts[1..], &path).unwrap();
    }

    #[test]
    fn resolves_preferred_main_and_falls_back_to_main_function() {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path();
        fs::create_dir_all(project.join("src")).unwrap();
        fs::write(project.join("src/main.rs"), "fn main() {}\n").unwrap();
        assert_eq!(
            resolve_main_file(project).unwrap(),
            project.join("src/main.rs").canonicalize().unwrap()
        );
        fs::remove_file(project.join("src/main.rs")).unwrap();
        fs::create_dir_all(project.join("src/bin")).unwrap();
        fs::write(project.join("src/bin/tool.rs"), "fn main() {}\n").unwrap();
        assert_eq!(
            resolve_main_file(project).unwrap(),
            project.join("src/bin/tool.rs").canonicalize().unwrap()
        );
    }

    #[test]
    fn zed_opens_the_main_file_in_the_existing_session() {
        let (program, args) = editor_command(Editor::Zed, Path::new("/project/src/main.rs"));
        assert_eq!(args, ["-e", "/project/src/main.rs"]);
        assert_eq!(
            display_command(program, &args),
            "zed -e /project/src/main.rs"
        );
    }

    #[test]
    fn vscode_reuses_the_current_window() {
        let (program, args) = editor_command(Editor::VsCode, Path::new("/project/src/main.rs"));
        assert_eq!(program, "code");
        assert_eq!(args, ["--reuse-window", "/project/src/main.rs"]);
        assert_eq!(
            display_command(program, &args),
            "code --reuse-window /project/src/main.rs"
        );
    }

    #[test]
    fn main_file_fallback_errors_when_no_entry_point_exists() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join("target/generated")).unwrap();
        fs::write(
            temp.path().join("target/generated/main.rs"),
            "fn main() {}\n",
        )
        .unwrap();
        fs::write(temp.path().join("lib.rs"), "pub fn helper() {}\n").unwrap();
        assert!(resolve_main_file(temp.path()).is_err());
    }

    #[test]
    fn zed_command_display_quotes_arguments() {
        let displayed = display_command(
            "zed",
            &["-e".into(), "/path/with spaces/src/main.rs".into()],
        );
        assert_eq!(displayed, "zed -e '/path/with spaces/src/main.rs'");
    }
}
