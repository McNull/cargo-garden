use anyhow::{Context, Result, bail};
use std::{collections::HashSet, fs, path::PathBuf, process::Command};

pub struct Store {
    pub playgrounds: PathBuf,
    pub config_path: PathBuf,
}

impl Store {
    pub fn initialize(root: PathBuf) -> Result<Self> {
        fs::create_dir_all(&root)
            .with_context(|| format!("Could not create {}", root.display()))?;
        let config_path = root.join("config.jsonc");
        if !config_path.exists() {
            fs::write(&config_path, crate::config::default_config())
                .with_context(|| format!("Could not create {}", config_path.display()))?;
        }
        Ok(Self {
            playgrounds: root,
            config_path,
        })
    }

    pub fn list(&self) -> Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in fs::read_dir(&self.playgrounds)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() && path.join("Cargo.toml").is_file() {
                names.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
        names.sort_by_key(|name| name.to_lowercase());
        Ok(names)
    }

    pub fn name_set(&self) -> Result<HashSet<String>> {
        let mut names = HashSet::new();
        for entry in fs::read_dir(&self.playgrounds)? {
            names.insert(entry?.file_name().to_string_lossy().into_owned());
        }
        Ok(names)
    }

    pub fn create(&self, name: &str, git_init: bool) -> Result<PathBuf> {
        crate::names::validate(name)?;
        let path = self.playgrounds.join(name);
        if self
            .name_set()?
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(name))
        {
            bail!("A playground named '{name}' already exists");
        }
        let mut command = Command::new("cargo");
        command.args(["new", "--bin", "--vcs"]);
        command.arg(if git_init { "git" } else { "none" });
        let output = command
            .arg(&path)
            .output()
            .context("Could not start Cargo; install Rust and Cargo first")?;
        if !output.status.success() {
            bail!(
                "Cargo could not create the playground: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        Ok(path)
    }

    pub fn rename(&self, old: &str, new: &str) -> Result<()> {
        crate::names::validate(old)?;
        crate::names::validate(new)?;
        let source = self.playgrounds.join(old);
        let target = self.playgrounds.join(new);
        if !source.is_dir() || !source.join("Cargo.toml").is_file() {
            bail!("Playground '{old}' no longer exists");
        }
        if old == new {
            return Ok(());
        }
        if self
            .name_set()?
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(new))
        {
            bail!("A playground named '{new}' already exists");
        }
        fs::rename(&source, &target)
            .with_context(|| format!("Could not rename '{old}' to '{new}'"))?;
        Ok(())
    }

    pub fn delete(&self, name: &str) -> Result<()> {
        crate::names::validate(name)?;
        let path = self.playgrounds.join(name);
        if !path.is_dir() || !path.join("Cargo.toml").is_file() {
            bail!("Playground '{name}' no longer exists");
        }
        fs::remove_dir_all(&path).with_context(|| format!("Could not delete playground '{name}'"))
    }

    pub fn absolute(&self, name: &str) -> Result<PathBuf> {
        self.playgrounds
            .join(name)
            .canonicalize()
            .with_context(|| format!("Could not resolve playground '{name}'"))
    }

    #[cfg(test)]
    pub fn contains(&self, name: &str) -> bool {
        self.playgrounds.join(name).is_dir()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initializes_lists_renames_and_deletes_playgrounds() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::initialize(temp.path().join("garden")).unwrap();
        assert!(store.config_path.is_file());
        assert_eq!(store.playgrounds, temp.path().join("garden"));
        fs::create_dir(store.playgrounds.join("sample")).unwrap();
        fs::write(store.playgrounds.join("sample/Cargo.toml"), "[package]").unwrap();
        assert_eq!(store.list().unwrap(), vec!["sample"]);
        store.rename("sample", "renamed").unwrap();
        assert!(store.contains("renamed"));
        store.delete("renamed").unwrap();
        assert!(!store.contains("renamed"));
    }

    #[test]
    fn creates_a_cargo_project_and_rejects_case_insensitive_duplicate() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::initialize(temp.path().join("garden")).unwrap();
        let project = store.create("sample-project", false).unwrap();
        assert!(project.join("Cargo.toml").is_file());
        assert!(!project.join(".git").exists());
        assert!(store.create("SAMPLE-PROJECT", false).is_err());
    }

    #[test]
    fn create_can_initialize_an_independent_git_repository() {
        let temp = tempfile::tempdir().unwrap();
        Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(temp.path())
            .status()
            .unwrap();
        let store = Store::initialize(temp.path().join("playgrounds")).unwrap();
        let project = store.create("git-project", true).unwrap();
        assert!(project.join("Cargo.toml").is_file());
        assert!(project.join(".git").is_dir());
    }
}
