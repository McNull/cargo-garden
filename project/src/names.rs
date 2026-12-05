use std::collections::HashSet;

const ADJECTIVES: &[&str] = &[
    "agile",
    "binary",
    "bright",
    "clever",
    "cozy",
    "curious",
    "fearless",
    "gentle",
    "graceful",
    "nimble",
    "patient",
    "rusty",
    "silent",
    "sunny",
    "vivid",
    "witty",
    "async",
    "atomic",
    "buffered",
    "cached",
    "debugging",
    "elegant",
    "fuzzy",
    "local",
    "modular",
    "recursive",
    "safe",
    "typed",
    "zero-cost",
    "pixel-perfect",
];
const NOUNS: &[&str] = &[
    "badger", "banana", "beacon", "bit", "compiler", "crab", "fern", "function", "gopher",
    "hamster", "kernel", "kitten", "lambda", "linter", "macros", "otter", "parser", "penguin",
    "pixel", "pointer", "puffin", "quokka", "raccoon", "runtime", "squirrel", "stack", "syntax",
    "tuple", "vector", "walrus", "wasm", "widget",
];

pub fn generate(existing: &HashSet<String>) -> String {
    for _ in 0..256 {
        let adjective = ADJECTIVES[rand::random_range(0..ADJECTIVES.len())];
        let noun = NOUNS[rand::random_range(0..NOUNS.len())].trim();
        let candidate = format!("{adjective}-{noun}");
        if !existing
            .iter()
            .any(|name| name.eq_ignore_ascii_case(&candidate))
        {
            return candidate;
        }
    }
    let mut suffix = 2;
    loop {
        let base = format!("{}-{}", ADJECTIVES[0], NOUNS[0].trim());
        let candidate = format!("{base}-{suffix}");
        if !existing
            .iter()
            .any(|name| name.eq_ignore_ascii_case(&candidate))
        {
            return candidate;
        }
        suffix += 1;
    }
}

pub fn validate(name: &str) -> anyhow::Result<()> {
    anyhow::ensure!(!name.trim().is_empty(), "Name cannot be empty");
    anyhow::ensure!(name.len() <= 64, "Name must be 64 characters or fewer");
    anyhow::ensure!(
        name == name.trim(),
        "Name cannot start or end with whitespace"
    );
    anyhow::ensure!(name != "." && name != "..", "That name is not allowed");
    anyhow::ensure!(
        name.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
        "Use only letters, numbers, hyphens, and underscores"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_names_are_unique_against_existing_names() {
        let existing = HashSet::from(["agile-badger".to_owned()]);
        let generated = generate(&existing);
        assert!(!existing.contains(&generated));
        assert!(generated.contains('-'));
    }

    #[test]
    fn generated_names_avoid_case_insensitive_collisions() {
        let existing = ADJECTIVES
            .iter()
            .flat_map(|adjective| {
                NOUNS
                    .iter()
                    .map(move |noun| format!("{}-{}", adjective.to_uppercase(), noun.trim()))
            })
            .collect::<HashSet<_>>();
        let name = generate(&existing);
        assert!(!existing.iter().any(|old| old.eq_ignore_ascii_case(&name)));
    }

    #[test]
    fn rejects_path_like_names() {
        assert!(validate("../escape").is_err());
        assert!(validate("nice-name_2").is_ok());
    }
}
