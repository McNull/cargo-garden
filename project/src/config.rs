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
    /// Runner definitions supplied in config.jsonc, before merging with built-ins.
    pub custom_runners: HashMap<String, Runner>,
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
    let mut custom_runners = HashMap::new();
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
            custom_runners.insert(name.clone(), Runner { command });
        }
    }
    let mut runners = builtin_runners();
    runners.extend(custom_runners.clone());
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
        custom_runners,
        git_init,
    })
}

pub fn save_runner_selection(path: &Path, selection: &RunnerSelection) -> Result<()> {
    let value = match selection {
        RunnerSelection::Auto => "\"auto\"".to_owned(),
        RunnerSelection::Disabled => "null".to_owned(),
        RunnerSelection::Named(name) => serde_json::to_string(name)?,
    };
    update_top_level_value(path, "runner", &value)
}

pub fn save_custom_runners(path: &Path, runners: &HashMap<String, Runner>) -> Result<()> {
    let value = serde_json::to_string_pretty(
        &runners
            .iter()
            .map(|(name, runner)| {
                (
                    name,
                    serde_json::json!({ "command": shell_words::join(runner.command.iter().cloned()) }),
                )
            })
            .collect::<std::collections::BTreeMap<_, _>>(),
    )?;
    update_top_level_value(path, "runners", &value)
}

/// Replace one top-level JSONC property while leaving all other source text,
/// including comments, untouched.
fn update_top_level_value(path: &Path, key: &str, value: &str) -> Result<()> {
    let source = std::fs::read_to_string(path)
        .with_context(|| format!("Could not read configuration at {}", path.display()))?;
    let (start, end, insertion) = top_level_property_value(&source, key)?;
    let updated = if let Some((start, end)) = start.zip(end) {
        format!("{}{}{}", &source[..start], value, &source[end..])
    } else if insertion.is_none() {
        let open = source
            .find('{')
            .context("Configuration must be an object")?;
        format!(
            "{}\n  \"{}\": {}{}",
            &source[..=open],
            key,
            value,
            &source[open + 1..]
        )
    } else {
        let close = source
            .rfind('}')
            .context("Configuration must be an object")?;
        let insertion = insertion.unwrap_or(close);
        let remainder = &source[insertion..close];
        let comma = if source[..insertion].trim_end().ends_with('{')
            || remainder.trim_start().starts_with(',')
        {
            ""
        } else {
            ","
        };
        format!(
            "{}{}{}\n  \"{}\": {}{}",
            &source[..insertion],
            comma,
            remainder,
            key,
            value,
            &source[close..]
        )
    };
    std::fs::write(path, updated)
        .with_context(|| format!("Could not write configuration at {}", path.display()))
}

/// Locate the value span for a top-level property in JSONC/JSON5 text. The
/// config's existing JSON5 parser validates the document before it is used.
fn top_level_property_value(
    source: &str,
    wanted: &str,
) -> Result<(Option<usize>, Option<usize>, Option<usize>)> {
    let bytes = source.as_bytes();
    let mut i = 0;
    skip_jsonc_trivia(bytes, &mut i);
    anyhow::ensure!(
        bytes.get(i) == Some(&b'{'),
        "Configuration must be an object"
    );
    i += 1;
    let mut last_value_end = None;
    loop {
        skip_jsonc_trivia(bytes, &mut i);
        if bytes.get(i) == Some(&b'}') || i >= bytes.len() {
            return Ok((None, None, last_value_end));
        }
        let key = if bytes[i] == b'\"' || bytes[i] == b'\'' {
            let quote = bytes[i];
            let start = i + 1;
            i += 1;
            while i < bytes.len() && (bytes[i] != quote || bytes[i - 1] == b'\\') {
                i += 1;
            }
            let key = &source[start..i];
            i = (i + 1).min(bytes.len());
            key.to_owned()
        } else {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'$')
            {
                i += 1;
            }
            source[start..i].to_owned()
        };
        skip_jsonc_trivia(bytes, &mut i);
        anyhow::ensure!(
            bytes.get(i) == Some(&b':'),
            "Invalid configuration property"
        );
        i += 1;
        skip_jsonc_trivia(bytes, &mut i);
        let start = i;
        let end = scan_jsonc_value_end(bytes, i)?;
        if key == wanted {
            return Ok((Some(start), Some(end), last_value_end));
        }
        last_value_end = Some(end);
        i = end;
        skip_jsonc_trivia(bytes, &mut i);
        if bytes.get(i) == Some(&b',') {
            i += 1;
        }
    }
}

fn skip_jsonc_trivia(bytes: &[u8], i: &mut usize) {
    loop {
        while bytes.get(*i).is_some_and(u8::is_ascii_whitespace) {
            *i += 1;
        }
        if bytes.get(*i..*i + 2) == Some(b"//") {
            *i += 2;
            while *i < bytes.len() && bytes[*i] != b'\n' {
                *i += 1;
            }
        } else if bytes.get(*i..*i + 2) == Some(b"/*") {
            *i += 2;
            while *i + 1 < bytes.len() && &bytes[*i..*i + 2] != b"*/" {
                *i += 1;
            }
            *i = (*i + 2).min(bytes.len());
        } else {
            break;
        }
    }
}

fn scan_jsonc_value_end(bytes: &[u8], start: usize) -> Result<usize> {
    let mut i = start;
    let mut stack = Vec::new();
    let mut quote = None;
    while i < bytes.len() {
        let ch = bytes[i];
        if let Some(q) = quote {
            if ch == b'\\' {
                i = (i + 2).min(bytes.len());
                continue;
            }
            if ch == q {
                quote = None;
            }
        } else if ch == b'\"' || ch == b'\'' {
            quote = Some(ch);
        } else if bytes.get(i..i + 2) == Some(b"//") {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        } else if bytes.get(i..i + 2) == Some(b"/*") {
            i += 2;
            while i + 1 < bytes.len() && &bytes[i..i + 2] != b"*/" {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        } else if matches!(ch, b'{' | b'[') {
            stack.push(ch);
        } else if ch == b'}' || ch == b']' {
            if stack.is_empty() {
                break;
            }
            stack.pop();
        } else if ch == b',' && stack.is_empty() {
            break;
        }
        i += 1;
    }
    let mut end = i;
    while end > start && bytes[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    anyhow::ensure!(end > start, "Configuration property has no value");
    Ok(end)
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

    #[test]
    fn config_writes_update_runner_properties_and_preserve_comments() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("config.jsonc");
        let contents = "// keep this comment\n{\n  runner: 'auto', // selection note\n  // custom runner note\n  gitInit: false\n}\n";
        std::fs::write(&path, contents).unwrap();

        save_runner_selection(&path, &RunnerSelection::Disabled).unwrap();
        let custom = HashMap::from([(
            "check".to_owned(),
            Runner {
                command: vec!["cargo".into(), "check".into()],
            },
        )]);
        save_custom_runners(&path, &custom).unwrap();
        let result = std::fs::read_to_string(&path).unwrap();

        assert!(result.contains("// keep this comment"));
        assert!(result.contains("// selection note"));
        assert!(result.contains("// custom runner note"));
        assert_eq!(load(&path).unwrap().runner, RunnerSelection::Disabled);
        assert_eq!(
            load(&path).unwrap().custom_runners["check"].command,
            ["cargo", "check"]
        );
    }

    #[test]
    fn config_writes_add_missing_properties_to_an_empty_object() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("config.jsonc");
        std::fs::write(&path, "{}\n").unwrap();
        save_runner_selection(&path, &RunnerSelection::Auto).unwrap();
        save_custom_runners(&path, &HashMap::new()).unwrap();
        let settings = load(&path).unwrap();
        assert_eq!(settings.runner, RunnerSelection::Auto);
        assert!(settings.custom_runners.is_empty());
    }
}
