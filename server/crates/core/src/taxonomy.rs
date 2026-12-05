//! Tagging rules loaded from config/taxonomy.yaml (group aliases + inferred rules).

use std::collections::HashMap;

use regex::Regex;

/// One inference rule.
#[derive(Debug, Clone)]
pub struct TaxonomyRule {
    /// Match against the entry name.
    pub name_regex: Option<Regex>,
    /// Match against the raw URL.
    pub url_regex: Option<Regex>,
    /// Tags added on hit.
    pub add: Vec<String>,
    /// Fields set on first hit (e.g. protocol).
    pub set: HashMap<String, String>,
}

/// The taxonomy document.
pub struct Taxonomy {
    /// group substring -> tags
    pub group_alias: Vec<(String, Vec<String>)>,
    /// Inference rules in order.
    pub rules: Vec<TaxonomyRule>,
}

#[derive(serde::Deserialize)]
struct RawRule {
    #[serde(default)]
    when: RawWhen,
    #[serde(default)]
    add: Vec<String>,
    #[serde(default)]
    set: HashMap<String, String>,
}

#[derive(serde::Deserialize, Default)]
struct RawWhen {
    #[serde(default)]
    name_regex: Option<String>,
    #[serde(default)]
    url_regex: Option<String>,
}

#[derive(serde::Deserialize)]
struct RawDoc {
    #[serde(default)]
    group_alias: HashMap<String, Vec<String>>,
    #[serde(default)]
    rules: Vec<RawRule>,
}

impl Taxonomy {
    /// Load and compile the taxonomy.
    pub fn load(path: &std::path::Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        Self::from_yaml(&text)
    }

    /// Parse the taxonomy from YAML text.
    pub fn from_yaml(text: &str) -> Result<Self, String> {
        let raw: RawDoc = serde_yaml::from_str(text).map_err(|e| e.to_string())?;
        let mut group_alias: Vec<(String, Vec<String>)> = raw.group_alias.into_iter().collect();
        group_alias.sort_by_key(|a| std::cmp::Reverse(a.0.len()));
        let mut rules = Vec::new();
        for r in raw.rules {
            let name_regex = match r.when.name_regex {
                Some(p) => Some(Regex::new(&p).map_err(|e| format!("name_regex {p:?}: {e}"))?),
                None => None,
            };
            let url_regex = match r.when.url_regex {
                Some(p) => Some(Regex::new(&p).map_err(|e| format!("url_regex {p:?}: {e}"))?),
                None => None,
            };
            rules.push(TaxonomyRule { name_regex, url_regex, add: r.add, set: r.set });
        }
        Ok(Self { group_alias, rules })
    }
}
