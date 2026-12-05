use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};

const DEFAULT_CONFIG: &str = r#"{
  // Runner to start after opening the project in your editor. Omitted means "auto"; null
  // disables it. "auto" uses Bacon when installed. Any other string is a
  // command and optional arguments, for example: "cargo run".
  "runner": "auto",
  // Initialize each new playground as its own Git repository.
  "gitInit": false
}
"#;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandSetting {
    Auto,
    Disabled,
    Command(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub runner: CommandSetting,
    pub git_init: bool,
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
    Ok(Settings {
        runner: parse_setting(raw.get("runner"), "runner")?,
        git_init,
    })
}

fn parse_setting(setting: Option<&serde_json::Value>, key: &str) -> Result<CommandSetting> {
    match setting {
        None => Ok(CommandSetting::Auto),
        Some(serde_json::Value::Null) => Ok(CommandSetting::Disabled),
        Some(serde_json::Value::String(value)) if value == "auto" => Ok(CommandSetting::Auto),
        Some(serde_json::Value::String(value)) => {
            let parts = shell_words::split(value)
                .with_context(|| format!("Could not parse the {key} command in config.jsonc"))?;
            anyhow::ensure!(!parts.is_empty(), "The {key} command cannot be empty");
            Ok(CommandSetting::Command(parts))
        }
        Some(_) => anyhow::bail!("The '{key}' setting in config.jsonc must be a string or null"),
    }
}

pub fn default_config() -> &'static str {
    DEFAULT_CONFIG
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_omitted_values_and_parses_commands() {
        let value: serde_json::Value = json5::from_str(r#"{ runner: null }"#).unwrap();
        assert_eq!(
            parse_setting(value.get("runner"), "runner").unwrap(),
            CommandSetting::Disabled
        );
        let empty: serde_json::Value = json5::from_str("{}").unwrap();
        assert_eq!(
            parse_setting(empty.get("runner"), "runner").unwrap(),
            CommandSetting::Auto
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
        let contents = "// keep this comment\n{ runner: 'cargo run --quiet' }\n";
        std::fs::write(&path, contents).unwrap();
        let settings = load(&path).unwrap();
        assert_eq!(
            settings.runner,
            CommandSetting::Command(vec!["cargo".into(), "run".into(), "--quiet".into()])
        );
        assert_eq!(std::fs::read_to_string(path).unwrap(), contents);
    }
}
