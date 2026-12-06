use crate::config::{Editor, Runner, RunnerSelection, Settings};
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
    if matches!(settings.runner, RunnerSelection::Disabled) {
        return Ok(messages);
    }

    match resolve_runner(settings, executable)? {
        Some(command) => {
            let command = expand_runner_args(&command, path);
            if let Some((program, args)) = command.split_first() {
                run_blocking(program, args, path)?;
                messages.push("Runner finished.".to_owned());
            }
        }
        None => messages.push("No automatic runner found. Install Bacon or Watchexec, configure a runner, or set runner to null.".to_owned()),
    }
    Ok(messages)
}

fn resolve_runner(
    settings: &Settings,
    is_executable: impl Fn(&str) -> bool,
) -> Result<Option<Vec<String>>> {
    match &settings.runner {
        RunnerSelection::Disabled => Ok(None),
        RunnerSelection::Named(name) => settings
            .runners
            .get(name)
            .map(|runner| Some(runner.command.clone()))
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "Runner '{name}' is not defined. Add it to the 'runners' object in config.jsonc."
                )
            }),
        RunnerSelection::Auto => Ok(["bacon", "watchexec"].into_iter().find_map(|name| {
            (is_executable(name))
                .then(|| settings.runners.get(name))
                .flatten()
                .map(|runner: &Runner| runner.command.clone())
        })),
    }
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

fn expand_runner_args(args: &[String], path: &Path) -> Vec<String> {
    let path = path.to_string_lossy();
    args.iter()
        .map(|arg| expand_runner_arg(arg, &path))
        .collect()
}

fn expand_runner_arg(arg: &str, path: &str) -> String {
    let mut expanded = String::with_capacity(arg.len());
    let mut remaining = arg;
    while !remaining.is_empty() {
        if let Some(rest) = remaining.strip_prefix("${PLAYGROUND_LOCATION}") {
            expanded.push_str(path);
            remaining = rest;
        } else if let Some(rest) = remaining.strip_prefix("$PLAYGROUND_LOCATION") {
            expanded.push_str(path);
            remaining = rest;
        } else {
            let character = remaining.chars().next().expect("remaining is not empty");
            expanded.push(character);
            remaining = &remaining[character.len_utf8()..];
        }
    }
    expanded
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
    use crate::config::{Runner, RunnerSelection};
    use std::collections::HashMap;

    #[test]
    fn executable_detection_uses_path() {
        assert!(executable("sh"));
        assert!(!executable("cargo-garden-definitely-not-a-command"));
    }

    #[test]
    fn automatic_runner_prefers_bacon_then_watchexec() {
        let settings = Settings {
            runner: RunnerSelection::Auto,
            runners: crate::config::builtin_runners(),
            custom_runners: HashMap::new(),
            git_init: false,
        };
        assert_eq!(
            resolve_runner(&settings, |name| name == "watchexec").unwrap(),
            Some(vec![
                "watchexec".into(),
                "-r".into(),
                "--project-origin".into(),
                "$PLAYGROUND_LOCATION".into(),
                "--".into(),
                "cargo".into(),
                "run".into()
            ])
        );
        assert_eq!(
            resolve_runner(&settings, |name| name == "bacon" || name == "watchexec").unwrap(),
            Some(vec!["bacon".into(), "run".into()])
        );
    }

    #[test]
    fn named_runner_uses_custom_definition() {
        let settings = Settings {
            runner: RunnerSelection::Named("check".into()),
            runners: HashMap::from([(
                "check".into(),
                Runner {
                    command: vec!["cargo".into(), "check".into()],
                },
            )]),
            custom_runners: HashMap::new(),
            git_init: false,
        };
        assert_eq!(
            resolve_runner(&settings, |_| false).unwrap(),
            Some(vec!["cargo".into(), "check".into()])
        );
    }

    #[test]
    fn runner_receives_absolute_playground_path_and_returns_to_caller() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().canonicalize().unwrap();
        let settings = Settings {
            runner: RunnerSelection::Named("test".into()),
            runners: HashMap::from([(
                "test".into(),
                Runner {
                    command: vec![
                        "/bin/sh".into(),
                        "-c".into(),
                        "test \"$PLAYGROUND_LOCATION\" = \"$PWD\"".into(),
                    ],
                },
            )]),
            custom_runners: HashMap::new(),
            git_init: false,
        };
        // Exercise the runner independently of editor launch.
        let parts = &settings.runners["test"].command;
        run_blocking(&parts[0], &parts[1..], &path).unwrap();
    }

    #[test]
    fn runner_location_placeholders_expand_without_splitting_paths() {
        let args = vec![
            "-w".into(),
            "$PLAYGROUND_LOCATION".into(),
            "--config=${PLAYGROUND_LOCATION}/watch.toml".into(),
        ];
        let path = Path::new("/path/with spaces");

        assert_eq!(
            expand_runner_args(&args, path),
            [
                "-w",
                "/path/with spaces",
                "--config=/path/with spaces/watch.toml"
            ]
        );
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
