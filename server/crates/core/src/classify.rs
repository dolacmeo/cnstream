//! Classification ported from scripts/collect.py: domestic filter, scope, tags, quality, official domains.

use std::collections::{BTreeSet, HashMap};

use regex::Regex;

use crate::taxonomy::Taxonomy;

fn re(p: &str) -> Regex {
    Regex::new(p).expect("static regex")
}

fn foreign() -> &'static Regex {
    static RE: once_cell::sync::Lazy<Regex> = once_cell::sync::Lazy::new(|| re(r"(?i)美国|美國|英国|英國|日本|韩国|韓國|俄罗斯|俄羅斯|法国|法國|德国|德國|印度|越南|泰国|泰國|新加坡|马来西亚|馬來西亞|印尼|菲律宾|菲律賓|澳大利亚|澳洲|加拿大|巴西|阿拉伯|以色列|土耳其|欧洲|歐洲|美洲|非洲|意大利|西班牙|荷兰|荷蘭|瑞典|瑞士|波兰|波蘭|葡萄牙|希腊|希臘|埃及|南非|墨西哥|阿根廷|VOA|BBC|CNN|NHK|KBS|MBC|SBS|Discovery|HBO|Bloomberg|Al ?Jazeera|Deutsche|France ?24|Sky News"));
    &RE
}

fn foreign_en() -> &'static Regex {
    static RE: once_cell::sync::Lazy<Regex> = once_cell::sync::Lazy::new(|| re(r"(?i)\b(BBC|CNN|NHK|KBS|MBC|SBS|ABC|CBS|NBC|FOX|ESPN|HBO|Bloomberg|Discovery|Netflix|Disney|Al ?Jazeera|France ?24|Deutsche|Sky News|RT|VOA|NHK World|Cartoon Network|National Geographic)\b"));
    &RE
}

fn cn_brand() -> &'static Regex {
    static RE: once_cell::sync::Lazy<Regex> = once_cell::sync::Lazy::new(|| re(r"(?i)CCTV|CGTN|CNR|CRI|China|中国|中央|新华"));
    &RE
}

fn hmt() -> &'static Regex {
    static RE: once_cell::sync::Lazy<Regex> = once_cell::sync::Lazy::new(|| re(r"(?i)TVB|翡翠|明珠|无线|無線|香港|澳门|澳門|澳视|澳視|澳广|澳廣|台湾|台灣|中视|中視|华视|華視|台视|台視|民视|民視|中天|东森|東森|三立|年代|非凡|公视|公視|客家|原民|大爱|大愛|Now ?TV|凤凰|鳳凰|澳亚|澳亞|莲花|蓮花|美亚|美亞|亚洲电视|亞洲電視"));
    &RE
}

fn province() -> &'static Regex {
    static RE: once_cell::sync::Lazy<Regex> = once_cell::sync::Lazy::new(|| re(r"北京|天津|河北|山西|内蒙古|辽宁|吉林|黑龙江|上海|江苏|浙江|安徽|福建|江西|山东|河南|湖北|湖南|广东|广西|海南|重庆|四川|贵州|云南|西藏|陕西|甘肃|青海|宁夏|新疆|石家庄|太原|沈阳|哈尔滨|南京|杭州|合肥|福州|南昌|济南|郑州|武汉|长沙|广州|南宁|海口|成都|贵阳|昆明|西安|兰州|西宁|银川|乌鲁木齐|深圳|青岛|大连|宁波|厦门|苏州|无锡"));
    &RE
}

fn cjk() -> &'static Regex {
    static RE: once_cell::sync::Lazy<Regex> = once_cell::sync::Lazy::new(|| re(r"[\u4e00-\u9fff]"));
    &RE
}

const GLOBAL_SOURCES: [&str; 2] = ["community-fanmingming-radio-index", "community-radio-browser-cn"];
const CJK_HOST_TLD: [&str; 5] = [".cn", ".com.cn", ".hk", ".tw", ".mo"];

/// Classifier with compiled rules and the official-domain allowlist.
pub struct Classifier {
    tax: Taxonomy,
    official: Vec<String>,
    quality: Vec<(Regex, &'static str)>,
}

/// Output of classification.
#[derive(Debug, Clone, Default)]
pub struct Classified {
    /// Sorted tags.
    pub tags: Vec<String>,
    /// Fields set by rules (protocol so far).
    pub fields: HashMap<String, String>,
    /// Quality guess.
    pub quality: String,
}

impl Classifier {
    /// Build from taxonomy and official-domains YAML.
    pub fn new(tax: Taxonomy, official_yaml: &str) -> Result<Self, String> {
        #[derive(serde::Deserialize)]
        struct Doc {
            #[serde(default)]
            domains: Vec<Dom>,
        }
        #[derive(serde::Deserialize)]
        struct Dom {
            domain: String,
        }
        let doc: Doc = serde_yaml::from_str(official_yaml).map_err(|e| e.to_string())?;
        let quality = [(r"(?i)8k", "uhd8k"), (r"(?i)4k", "uhd4k"), (r"(?i)1080", "fhd"), (r"(?i)720", "hd"), (r"(?i)576|540", "sd")]
            .iter().map(|(p, v)| (re(p), *v)).collect();
        Ok(Self { tax, official: doc.domains.into_iter().map(|d| d.domain).collect(), quality })
    }

    /// True when the host or a parent domain is in the official allowlist.
    /// The official domain allowlist.
    pub fn official_domains(&self) -> &[String] {
        &self.official
    }

    pub fn is_official(&self, host: &str) -> bool {
        self.official.iter().any(|d| host == d || host.ends_with(&format!(".{d}")))
    }

    /// Whether the entry is domestic (overseas entries are dropped).
    pub fn domestic(&self, name: &str, host: &str, source_id: &str) -> bool {
        if foreign().is_match(name) || foreign_en().is_match(name) {
            return false;
        }
        if GLOBAL_SOURCES.contains(&source_id) {
            return hmt().is_match(name) || cn_brand().is_match(name) || cjk().is_match(name) || CJK_HOST_TLD.iter().any(|t| host.ends_with(t));
        }
        true
    }

    /// Scope: hmt / province / national.
    pub fn scope_of(&self, name: &str, host: &str) -> &'static str {
        if hmt().is_match(name) || host.ends_with(".hk") || host.ends_with(".tw") || host.ends_with(".mo") {
            return "hmt";
        }
        if province().is_match(name) {
            return "province";
        }
        "national"
    }

    /// Tags, fields and quality for one entry.
    pub fn classify(&self, name: &str, url: &str, group: Option<&str>) -> Classified {
        let mut tags: BTreeSet<String> = BTreeSet::new();
        let mut fields: HashMap<String, String> = HashMap::new();
        if let Some(g) = group {
            for (alias, vals) in &self.tax.group_alias {
                if g.contains(alias.as_str()) {
                    tags.extend(vals.iter().cloned());
                }
            }
        }
        for rule in &self.tax.rules {
            let mut hit = true;
            if let Some(r) = &rule.name_regex {
                hit = hit && r.is_match(name);
            }
            if let Some(r) = &rule.url_regex {
                hit = hit && r.is_match(url);
            }
            if hit {
                tags.extend(rule.add.iter().cloned());
                for (k, v) in &rule.set {
                    fields.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }
        }
        if tags.is_empty() {
            tags.insert("category/unknown".into());
        }
        let mut quality = "unknown".to_string();
        for (r, val) in &self.quality {
            if r.is_match(name) {
                quality = val.to_string();
                break;
            }
        }
        Classified { tags: tags.into_iter().collect(), fields, quality }
    }
}
