//! 資料落地：`data/YYYY-MM-DD.jsonl` ＋ `runs.jsonl`。

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VideoDoc {
    pub id: String,
    pub source: String,
    pub external_id: String,
    pub channel_id: String,
    pub channel_name: String,
    pub channel_group: String,
    pub title: String,
    pub url: String,
    pub published_at: String,
    pub updated_at: String,
    pub description: String,
    pub views: Option<u64>,
    pub content_hash: String,
    pub idempotency_key: String,
    pub fetched_at: String,
    pub lang: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunSummary {
    pub run_at: String,
    pub date: String,
    pub duration_ms: u64,
    pub channels: usize,
    pub ok: usize,
    pub failed: usize,
    pub failed_ids: Vec<String>,
    pub fetched: usize,
    pub inserted: usize,
    pub skipped: usize,
}

pub fn load_keys(data_dir: &Path, max_files: usize) -> HashSet<String> {
    let mut keys = HashSet::new();
    let Ok(rd) = std::fs::read_dir(data_dir) else {
        return keys;
    };
    let mut files: Vec<_> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("jsonl"))
        .collect();
    files.sort();
    if files.len() > max_files {
        files = files.split_off(files.len() - max_files);
    }
    for path in files {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(line)
                && let Some(k) = v.get("idempotency_key").and_then(|x| x.as_str())
            {
                keys.insert(k.to_string());
            }
        }
    }
    keys
}

pub fn append_docs(data_dir: &Path, date: &str, docs: &[VideoDoc]) -> Result<usize, String> {
    std::fs::create_dir_all(data_dir)
        .map_err(|e| format!("建立 {} 失敗：{e}", data_dir.display()))?;
    if docs.is_empty() {
        return Ok(0);
    }
    let path = data_dir.join(format!("{date}.jsonl"));
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| format!("開啟 {} 失敗：{e}", path.display()))?;
    let mut written = 0usize;
    for d in docs {
        let line = serde_json::to_string(d).map_err(|e| format!("序列化失敗：{e}"))?;
        writeln!(file, "{line}").map_err(|e| format!("寫入 {} 失敗：{e}", path.display()))?;
        written += 1;
    }
    file.flush().map_err(|e| format!("flush 失敗：{e}"))?;
    Ok(written)
}

pub fn append_run(path: &Path, run: &RunSummary) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| format!("建立目錄失敗：{e}"))?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("開啟 {} 失敗：{e}", path.display()))?;
    let line = serde_json::to_string(run).map_err(|e| format!("序列化失敗：{e}"))?;
    writeln!(file, "{line}").map_err(|e| format!("寫入失敗：{e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tianshu-zane-test-{tag}-{}-{}",
            std::process::id(),
            super::super::util::now_unix()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn sample(key: &str) -> VideoDoc {
        VideoDoc {
            id: format!("itm_{}", &key[..16.min(key.len())]),
            source: "youtube".into(),
            external_id: "vid1".into(),
            channel_id: "UC1".into(),
            channel_name: "測試頻道".into(),
            channel_group: "news_finance".into(),
            title: "標題".into(),
            url: "https://www.youtube.com/watch?v=vid1".into(),
            published_at: "2026-12-23T00:00:00Z".into(),
            updated_at: "2026-12-23T00:00:00Z".into(),
            description: "描述".into(),
            views: Some(1),
            content_hash: "h".into(),
            idempotency_key: key.into(),
            fetched_at: "2026-12-23T01:00:00Z".into(),
            lang: "zh-TW".into(),
            status: "fetched".into(),
        }
    }

    #[test]
    fn appends_and_loads_keys() {
        let dir = tmp_dir("store");
        let k1 = "a".repeat(64);
        let k2 = "b".repeat(64);
        assert_eq!(
            append_docs(&dir.join("data"), "2026-12-23", &[sample(&k1)]).unwrap(),
            1
        );
        assert_eq!(
            append_docs(&dir.join("data"), "2026-12-23", &[sample(&k1), sample(&k2)]).unwrap(),
            2
        );
        let keys = load_keys(&dir.join("data"), 7);
        assert_eq!(keys.len(), 2);
        assert!(keys.contains(&k1) && keys.contains(&k2));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_keys_ignores_missing_dir() {
        let dir = tmp_dir("missing");
        assert!(load_keys(&dir.join("data"), 7).is_empty());
    }

    #[test]
    fn appends_run_summary() {
        let dir = tmp_dir("run");
        let path = dir.join("runs.jsonl");
        let run = RunSummary {
            run_at: "2026-12-23T01:00:00Z".into(),
            date: "2026-12-23".into(),
            duration_ms: 1000,
            channels: 2,
            ok: 1,
            failed: 1,
            failed_ids: vec!["x: HTTP 503".into()],
            fetched: 10,
            inserted: 5,
            skipped: 5,
        };
        append_run(&path, &run).unwrap();
        append_run(&path, &run).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().count(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
