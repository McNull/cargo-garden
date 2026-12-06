use anyhow::{Context, Result, bail};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

const DEFAULT_CONFIG: &str = r#"{
  // Runner to start after opening the project in your editor. Omitted means
  // "auto" (Bacon first, then Watchexec); null disables it. Otherwise, use a
  // runner name from the built-in or custom runner list.
  "runner": "auto",
  // Optional custom runners are merged with built-ins. Custom definitions
  // override built-ins with the same name. In command arguments,
  // $PLAYGROUND_LOCATION (or ${PLAYGROUND_LOCATION}) expands to the selected
  // playground's absolute path without splitting paths that contain spaces.
  // "runners": {
  //   "watchexec": {
  //     "command": "watchexec -r --project-origin $PLAYGROUND_LOCATION -- cargo run"
  //   },
  //   "bacon": { "command": "bacon run" },
  //   "release": { "command": "cargo run --release" }
  // },
  // Initialize each new playground as its own Git repository.
  "gitInit": false
}
"#;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunnerSelection {
    Auto,
    Disabled,
    Named(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Runner {
    pub command: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub runner: RunnerSelection,
    pub runners: HashMap<String, Runner>,
    pub git_init: bool,
}

pub fn builtin_runners() -> HashMap<String, Runner> {
    [
        ("bacon", "bacon run"),
        (
            "watchexec",
            "watchexec -r --project-origin $PLAYGROUND_LOCATION -- cargo run",
        ),
    ]
    .into_iter()
    .map(|(name, command)| {
        let parts = shell_words::split(command).expect("built-in runner command is valid");
        (name.to_owned(), Runner { command: parts })
    })
    .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Editor {
    Zed,
    VsCode,
}

impl Editor {
    pub fn name(self) -> &'static str {
        match self {
            Self::Zed => "Zed",
            Self::VsCode => "VS Code",
        }
    }
}

pub fn playground_root(override_root: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(root) = override_root {
        return Ok(root);
    }
    if !cfg!(target_os = "macos") && !cfg!(target_os = "linux") {
        bail!("cargo-garden supports macOS and Linux only")
    }
    Ok(std::env::current_dir()
        .context("Could not determine the current working directory")?
        .join("playgrounds"))
}

pub fn ensure_clean_working_directory(cwd: &Path) -> Result<()> {
    if cwd.join("Cargo.toml").is_file() {
        bail!(
            "Nested playgrounds are not yet supported. Start cargo-garden from a clean directory without a Cargo.toml in the current working directory. The --root option does not change this requirement."
        );
    }
    Ok(())
}

pub fn detect_editor(
    term_program: Option<&str>,
    zed_environment: Option<&str>,
    zed_term: Option<&str>,
) -> Option<Editor> {
    match term_program {
        Some("zed") => Some(Editor::Zed),
        Some("vscode") => Some(Editor::VsCode),
        _ if zed_environment == Some("cli") && zed_term == Some("true") => Some(Editor::Zed),
        _ => None,
    }
}

pub fn current_editor() -> Result<Editor, &'static str> {
    detect_editor(
        std::env::var("TERM_PROGRAM").ok().as_deref(),
        std::env::var("ZED_ENVIRONMENT").ok().as_deref(),
        std::env::var("ZED_TERM").ok().as_deref(),
    )
    .ok_or("cargo-garden must be started from a Zed or VS Code integrated terminal (TERM_PROGRAM=zed or TERM_PROGRAM=vscode).")
}

pub fn load(path: &Path) -> Result<Settings> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("Could not read configuration at {}", path.display()))?;
    let raw: serde_json::Value = json5::from_str(&text)
        .with_context(|| format!("Invalid JSONC configuration at {}", path.display()))?;
    anyhow::ensure!(raw.is_object(), "Configuration must be an object");
    let git_init = match raw.get("gitInit") {
        None => false,
        Some(serde_json::Value::Bool(enabled)) => *enabled,
        Some(_) => anyhow::bail!("The 'gitInit' setting in config.jsonc must be a boolean"),
    };
    let mut runners = builtin_runners();
    if let Some(custom) = raw.get("runners") {
        let custom = custom
            .as_object()
            .context("The 'runners' setting in config.jsonc must be an object")?;
        for (name, definition) in custom {
            anyhow::ensure!(!name.trim().is_empty(), "Runner names cannot be empty");
            let definition = definition
                .as_object()
                .with_context(|| format!("Runner '{name}' in config.jsonc must be an object"))?;
            let command = definition
                .get("command")
                .and_then(serde_json::Value::as_str)
                .with_context(|| {
                    format!("Runner '{name}' must have a string 'command' in config.jsonc")
                })?;
            let command = parse_command(command, &format!("runner '{name}'"))?;
            runners.insert(name.clone(), Runner { command });
        }
    }
    let runner = parse_runner_selection(raw.get("runner"))?;
    if let RunnerSelection::Named(name) = &runner {
        anyhow::ensure!(
            runners.contains_key(name),
            "Runner '{name}' is not defined. Add it to the 'runners' object in config.jsonc."
        );
    }
    Ok(Settings {
        runner,
        runners,
        git_init,
    })
}

fn parse_runner_selection(setting: Option<&serde_json::Value>) -> Result<RunnerSelection> {
    match setting {
        None => Ok(RunnerSelection::Auto),
        Some(serde_json::Value::Null) => Ok(RunnerSelection::Disabled),
        Some(serde_json::Value::String(value)) if value == "auto" => Ok(RunnerSelection::Auto),
        Some(serde_json::Value::String(value)) if !value.trim().is_empty() => {
            Ok(RunnerSelection::Named(value.clone()))
        }
        Some(serde_json::Value::String(_)) => {
            anyhow::bail!("The 'runner' setting in config.jsonc cannot be empty")
        }
        Some(_) => anyhow::bail!(
            "The 'runner' setting in config.jsonc must be a runner name, 'auto', or null"
        ),
    }
}

fn parse_command(command: &str, description: &str) -> Result<Vec<String>> {
    let parts = shell_words::split(command)
        .with_context(|| format!("Could not parse the {description} command in config.jsonc"))?;
    anyhow::ensure!(
        !parts.is_empty(),
        "The {description} command cannot be empty"
    );
    Ok(parts)
}

pub fn default_config() -> &'static str {
    DEFAULT_CONFIG
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runner_selection_defaults_and_parses_names() {
        let value: serde_json::Value = json5::from_str(r#"{ runner: null }"#).unwrap();
        assert_eq!(
            parse_runner_selection(value.get("runner")).unwrap(),
            RunnerSelection::Disabled
        );
        let empty: serde_json::Value = json5::from_str("{}").unwrap();
        assert_eq!(
            parse_runner_selection(empty.get("runner")).unwrap(),
            RunnerSelection::Auto
        );
        let named: serde_json::Value = json5::from_str(r#"{ runner: 'watchexec' }"#).unwrap();
        assert_eq!(
            parse_runner_selection(named.get("runner")).unwrap(),
            RunnerSelection::Named("watchexec".into())
        );
    }

    #[test]
    fn git_init_defaults_to_false_and_requires_a_boolean() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("config.jsonc");
        std::fs::write(&path, "{}").unwrap();
        assert!(!load(&path).unwrap().git_init);

        std::fs::write(&path, "{ gitInit: true }").unwrap();
        assert!(load(&path).unwrap().git_init);

        std::fs::write(&path, "{ gitInit: 'yes' }").unwrap();
        assert!(load(&path).is_err());
    }

    #[test]
    fn root_override_is_used_verbatim() {
        let root = PathBuf::from("relative-root");
        assert_eq!(playground_root(Some(root.clone())).unwrap(), root);
    }

    #[test]
    fn clean_working_directory_must_not_contain_cargo_manifest() {
        let temp = tempfile::tempdir().unwrap();
        ensure_clean_working_directory(temp.path()).unwrap();

        std::fs::write(temp.path().join("Cargo.toml"), "[package]\n").unwrap();
        let error = ensure_clean_working_directory(temp.path()).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("Nested playgrounds are not yet supported")
        );
        assert!(
            error
                .to_string()
                .contains("--root option does not change this requirement")
        );
    }

    #[test]
    fn default_root_is_playgrounds_in_the_current_directory() {
        let expected = std::env::current_dir().unwrap().join("playgrounds");
        assert_eq!(playground_root(None).unwrap(), expected);
    }

    #[test]
    fn loads_commented_config_and_preserves_its_contents() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("config.jsonc");
        let contents = "// keep this comment\n{ runner: 'custom', runners: { custom: { command: 'cargo run --quiet' } } }\n";
        std::fs::write(&path, contents).unwrap();
        let settings = load(&path).unwrap();
        assert_eq!(settings.runner, RunnerSelection::Named("custom".into()));
        assert_eq!(std::fs::read_to_string(path).unwrap(), contents);
    }

    #[test]
    fn custom_runners_merge_and_override_builtins() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("config.jsonc");
        std::fs::write(
            &path,
            r#"{
                runner: "watchexec",
                runners: {
                    watchexec: { command: "echo custom" },
                    check: { command: "cargo check" }
                }
            }"#,
        )
        .unwrap();
        let settings = load(&path).unwrap();
        assert_eq!(settings.runners["watchexec"].command, ["echo", "custom"]);
        assert_eq!(settings.runners["bacon"].command, ["bacon", "run"]);
        assert_eq!(settings.runners["check"].command, ["cargo", "check"]);
    }

    #[test]
    fn malformed_custom_runner_is_rejected() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("config.jsonc");
        std::fs::write(&path, r#"{ runners: { broken: { command: "  " } } }"#).unwrap();
        assert!(
            load(&path)
                .unwrap_err()
                .to_string()
                .contains("cannot be empty")
        );
    }

    #[test]
    fn unknown_runner_name_is_rejected_during_config_load() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("config.jsonc");
        std::fs::write(&path, r#"{ runner: "missing" }"#).unwrap();
        assert!(
            load(&path)
                .unwrap_err()
                .to_string()
                .contains("Runner 'missing' is not defined")
        );
    }

    #[test]
    fn generated_default_config_is_parseable_and_has_builtin_runners() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("config.jsonc");
        std::fs::write(&path, default_config()).unwrap();
        let settings = load(&path).unwrap();
        assert_eq!(settings.runner, RunnerSelection::Auto);
        assert!(settings.runners.contains_key("bacon"));
        assert!(settings.runners.contains_key("watchexec"));
    }
}
