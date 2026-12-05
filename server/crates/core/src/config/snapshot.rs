//! Loading the four configuration directories into one immutable snapshot.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use walkdir::WalkDir;

use super::error::ConfigError;
use super::rules::{validate_rule, Rule, Rules};
use super::sources::{Source, SourceType, SourcesFile};

/// Where the configuration lives (the config/ directory, mounted read-only in Docker).
#[derive(Debug, Clone)]
pub struct ConfigDirs {
    /// Root directory.
    pub root: PathBuf,
}

impl ConfigDirs {
    /// sources.d
    pub fn sources_d(&self) -> PathBuf { self.root.join("sources.d") }
    /// rules.d
    pub fn rules_d(&self) -> PathBuf { self.root.join("rules.d") }
    /// scripts
    pub fn scripts(&self) -> PathBuf { self.root.join("scripts") }
    /// anchor
    pub fn anchor(&self) -> PathBuf { self.root.join("anchor") }
}

/// One configuration file and its hash.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct FileEntry {
    /// Path relative to the config root, with / separators.
    pub path: String,
    /// Lowercase hex SHA-256 of the file bytes.
    pub sha256: String,
    /// Size in bytes.
    pub bytes: u64,
}

/// A script discovered under config/scripts.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct ScriptEntry {
    /// File stem, e.g. "m3u" or "douyin".
    pub id: String,
    /// Category: "kinds" or "platforms" (first path component under scripts/).
    pub category: String,
    /// Path relative to the config root.
    pub path: String,
    /// SHA-256 of the source.
    pub sha256: String,
}

/// An immutable view of all configuration, swapped atomically on reload.
#[derive(Debug, Clone)]
pub struct ConfigSnapshot {
    /// Short hash identifying this exact set of files.
    pub version: String,
    /// When this snapshot was built.
    pub loaded_at: DateTime<Utc>,
    /// Every file that makes up the snapshot, sorted by path.
    pub files: Vec<FileEntry>,
    /// All sources from sources.d, sorted by source_id.
    pub sources: Vec<Source>,
    /// Merged rules.
    pub rules: Rules,
    /// Which rule kinds were present as files.
    pub rule_kinds: Vec<String>,
    /// Scripts inventory.
    pub scripts: Vec<ScriptEntry>,
}

impl ConfigSnapshot {
    /// Look up a file entry by path.
    pub fn file(&self, path: &str) -> Option<&FileEntry> {
        self.files.iter().find(|f| f.path == path)
    }

    /// Number of sources per type.
    pub fn sources_by_type(&self) -> BTreeMap<String, usize> {
        let mut m: BTreeMap<String, usize> = BTreeMap::new();
        for t in [SourceType::Iptv, SourceType::Radio, SourceType::Vod, SourceType::Live, SourceType::Music] {
            m.insert(t.as_str().to_string(), self.sources.iter().filter(|s| s.source_type == t).count());
        }
        m
    }

    /// The forward rule User-Agent with <version> expanded.
    pub fn user_agent(&self) -> String {
        self.rules.forward.user_agent.replace("<version>", crate::VERSION)
    }

    /// Build the manifest document for this snapshot.
    pub fn manifest(&self) -> Manifest {
        Manifest {
            version: self.version.clone(),
            generated_at: Utc::now().to_rfc3339(),
            sources_by_type: self.sources_by_type(),
            rule_kinds: self.rule_kinds.clone(),
            scripts: self.scripts.iter().map(|s| s.id.clone()).collect(),
            files: self.files.clone(),
        }
    }
}

/// The generated config/manifest.json.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct Manifest {
    /// Snapshot version.
    pub version: String,
    /// When the manifest was written (RFC 3339).
    pub generated_at: String,
    /// Sources per type.
    pub sources_by_type: BTreeMap<String, usize>,
    /// Rule kinds present as files.
    pub rule_kinds: Vec<String>,
    /// Script ids.
    pub scripts: Vec<String>,
    /// Files in the snapshot.
    pub files: Vec<FileEntry>,
}

fn rel(root: &Path, p: &Path) -> String {
    p.strip_prefix(root).unwrap_or(p).to_string_lossy().replace('\\', "/")
}

fn hash_bytes(b: &[u8]) -> String {
    hex::encode(Sha256::digest(b))
}

fn read_hashed(root: &Path, p: &Path) -> Result<(String, String, u64), ConfigError> {
    let bytes = std::fs::read(p).map_err(|e| ConfigError::Io { path: rel(root, p), source: e })?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let hash = hash_bytes(&bytes);
    Ok((text, hash, bytes.len() as u64))
}

fn list_files(dir: &Path, root: &Path, exts: &[&str]) -> Result<Vec<PathBuf>, ConfigError> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(|e| ConfigError::Io { path: rel(root, dir), source: e })? {
        let entry = entry.map_err(|e| ConfigError::Io { path: rel(root, dir), source: e })?;
        let p = entry.path();
        if p.is_file() && p.extension().and_then(|e| e.to_str()).is_some_and(|e| exts.contains(&e)) {
            out.push(p);
        }
    }
    out.sort();
    Ok(out)
}

/// Load a snapshot from dirs. script_validator compiles each .js file (may be a no-op).
pub fn load_snapshot(dirs: &ConfigDirs, script_validator: &dyn Fn(&Path) -> Result<(), String>) -> Result<ConfigSnapshot, ConfigError> {
    let root = &dirs.root;
    let mut files: Vec<FileEntry> = Vec::new();

    // sources.d
    let mut sources: Vec<Source> = Vec::new();
    let mut source_file_of: HashMap<String, String> = HashMap::new();
    for p in list_files(&dirs.sources_d(), root, &["yaml", "yml"])? {
        let (text, hash, bytes) = read_hashed(root, &p)?;
        let path = rel(root, &p);
        let doc: SourcesFile = serde_yaml::from_str(&text).map_err(|e| ConfigError::Parse { path: path.clone(), message: e.to_string() })?;
        if doc.schema != "cnstream/sources/v1" {
            return Err(ConfigError::Validate { path: path.clone(), message: format!("schema must be cnstream/sources/v1, got '{}'", doc.schema) });
        }
        for s in &doc.sources {
            s.validate(&path)?;
            if let Some(first) = source_file_of.get(&s.source_id) {
                return Err(ConfigError::DuplicateSource { id: s.source_id.clone(), path: path.clone(), first: first.clone() });
            }
            source_file_of.insert(s.source_id.clone(), path.clone());
        }
        sources.extend(doc.sources);
        files.push(FileEntry { path, sha256: hash, bytes });
    }
    sources.sort_by(|a, b| a.source_id.cmp(&b.source_id));

    // rules.d
    let mut rules = Rules::default();
    let mut rule_kinds: Vec<String> = Vec::new();
    let mut rule_paths: HashMap<String, String> = HashMap::new();
    for p in list_files(&dirs.rules_d(), root, &["yaml", "yml"])? {
        let (text, hash, bytes) = read_hashed(root, &p)?;
        let path = rel(root, &p);
        let rule: Rule = serde_yaml::from_str(&text).map_err(|e| ConfigError::Parse { path: path.clone(), message: e.to_string() })?;
        validate_rule(&rule, &path)?;
        let kind = rule.kind().to_string();
        if let Some(first) = rule_paths.get(&kind) {
            return Err(ConfigError::DuplicateRule { kind, path: path.clone(), first: first.clone() });
        }
        rule_paths.insert(kind.clone(), path.clone());
        rule_kinds.push(kind);
        match rule {
            Rule::Filter(r) => rules.filter = r,
            Rule::Normalize(r) => rules.normalize = r,
            Rule::Mapping(r) => rules.mapping = r,
            Rule::Merge(r) => rules.merge = r,
            Rule::Playlist(r) => rules.playlist = r,
            Rule::Forward(r) => rules.forward = r,
            Rule::Schedule(r) => rules.schedule = r,
        }
        files.push(FileEntry { path, sha256: hash, bytes });
    }
    rule_kinds.sort();

    // scripts
    let mut scripts: Vec<ScriptEntry> = Vec::new();
    if dirs.scripts().exists() {
        let mut js: Vec<PathBuf> = WalkDir::new(dirs.scripts())
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file() && e.path().extension().is_some_and(|x| x == "js"))
            .map(|e| e.into_path())
            .collect();
        js.sort();
        for p in js {
            let (text, hash, bytes) = read_hashed(root, &p)?;
            let path = rel(root, &p);
            if let Err(msg) = script_validator(&p) {
                return Err(ConfigError::Script { path: path.clone(), message: msg });
            }
            let _ = text;
            let id = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let category = p.strip_prefix(dirs.scripts()).ok().and_then(|r| r.components().next()).map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
            scripts.push(ScriptEntry { id, category, path: path.clone(), sha256: hash.clone() });
            files.push(FileEntry { path, sha256: hash, bytes });
        }
    }

    // anchor (JSON only)
    for p in list_files(&dirs.anchor(), root, &["json"])? {
        let (_text, hash, bytes) = read_hashed(root, &p)?;
        files.push(FileEntry { path: rel(root, &p), sha256: hash, bytes });
    }

    files.sort_by(|a, b| a.path.cmp(&b.path));
    let version = hash_bytes(files.iter().map(|f| format!("{}\n{}\n", f.path, f.sha256)).collect::<Vec<_>>().join("").as_bytes())[..12].to_string();
    Ok(ConfigSnapshot { version, loaded_at: Utc::now(), files, sources, rules, rule_kinds, scripts })
}

/// JSON Schemas for every configuration type, derived from the Rust types.
pub fn json_schemas() -> serde_json::Value {
    let doc = |name: &str, v: serde_json::Value| (name.to_string(), v);
    let mut m = serde_json::Map::new();
    m.insert("$schema".into(), "https://json-schema.org/draft/2020-12/schema".into());
    for (k, v) in [
        doc("sources-file", serde_json::to_value(schemars::schema_for!(SourcesFile)).unwrap_or_default()),
        doc("rule", serde_json::to_value(schemars::schema_for!(Rule)).unwrap_or_default()),
        doc("forward-rule", serde_json::to_value(schemars::schema_for!(super::rules::ForwardRule)).unwrap_or_default()),
        doc("schedule-rule", serde_json::to_value(schemars::schema_for!(super::rules::ScheduleRule)).unwrap_or_default()),
        doc("manifest", serde_json::to_value(schemars::schema_for!(Manifest)).unwrap_or_default()),
    ] {
        m.insert(k, v);
    }
    serde_json::Value::Object(m)
}
