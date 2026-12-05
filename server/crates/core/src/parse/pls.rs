//! PLS playlist parser (File1=... / Title1=...).

use super::RawEntry;

/// Parse a PLS playlist.
pub fn parse(text: &str) -> Vec<RawEntry> {
    let mut files: Vec<(usize, String)> = Vec::new();
    let mut titles: std::collections::HashMap<usize, String> = std::collections::HashMap::new();
    for line in text.lines() {
        let s = line.trim();
        if s.is_empty() || s.starts_with('[') || s.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = s.split_once('=') {
            let k = k.trim();
            let v = v.trim();
            let num = |prefix: &str| k.to_ascii_lowercase().strip_prefix(prefix).and_then(|n| n.parse::<usize>().ok());
            if let Some(n) = num("file") {
                files.push((n, v.to_string()));
            } else if let Some(n) = num("title") {
                titles.insert(n, v.to_string());
            }
        }
    }
    files.sort();
    files.into_iter().map(|(n, url)| RawEntry { name: titles.get(&n).cloned().unwrap_or_default(), url, group: None, tvg_id: None, extinf: None }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_files_and_titles() {
        let v = parse("[playlist]\nFile1=http://a/1.mp3\nTitle1=Radio One\nLength1=-1\n");
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "Radio One");
        assert_eq!(v[0].url, "http://a/1.mp3");
    }
}
