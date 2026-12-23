//! TIANSHU YT 頻道蒐集系統（Z-01）引擎。
//!
//! 用法：
//!   tianshu-zane collect [--config channels.json] [--out .]
//!       [--only id1,id2] [--group tech_ai,news_finance] [--limit 15]
//!       [--concurrency 1] [--sleep-ms 600]
//!   tianshu-zane list [--config channels.json]
//!   tianshu-zane version | help
//!
//! 輸出：
//!   <out>/data/YYYY-MM-DD.jsonl（附加新影片；冪等鍵去重，讀最近 7 天檔）
//!   <out>/runs.jsonl（每次執行摘要一行）

mod atom;
mod collect;
mod config;
mod store;
mod util;

use collect::ChannelOutcome;
use config::Channel;
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use store::{RunSummary, VideoDoc};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const USER_AGENT: &str = "TIANSHU-Zane/0.1 (+https://github.com/elevote88-svg/TIANSHU-Zane)";
const LOAD_KEYS_FILES: usize = 7;

#[derive(Debug, Clone)]
struct Opts {
    cmd: String,
    config: PathBuf,
    out: PathBuf,
    only: Vec<String>,
    groups: Vec<String>,
    limit: usize,
    concurrency: usize,
    sleep_ms: u64,
}

impl Default for Opts {
    fn default() -> Self {
        Self {
            cmd: "collect".into(),
            config: PathBuf::from("channels.json"),
            out: PathBuf::from("."),
            only: Vec::new(),
            groups: Vec::new(),
            limit: 15,
            concurrency: 1,
            sleep_ms: 600,
        }
    }
}

fn parse_list(v: &str) -> Vec<String> {
    v.split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn parse_args(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts::default();
    let mut i = 0;
    let mut cmd_set = false;
    while i < args.len() {
        let a = &args[i];
        match a.as_str() {
            "--config" => {
                i += 1;
                o.config = PathBuf::from(args.get(i).ok_or("--config 缺值")?);
            }
            "--out" => {
                i += 1;
                o.out = PathBuf::from(args.get(i).ok_or("--out 缺值")?);
            }
            "--only" => {
                i += 1;
                o.only = parse_list(args.get(i).ok_or("--only 缺值")?);
            }
            "--group" => {
                i += 1;
                o.groups = parse_list(args.get(i).ok_or("--group 缺值")?);
            }
            "--limit" => {
                i += 1;
                o.limit = args
                    .get(i)
                    .ok_or("--limit 缺值")?
                    .parse()
                    .map_err(|_| "--limit 需為數字")?;
            }
            "--concurrency" => {
                i += 1;
                o.concurrency = args
                    .get(i)
                    .ok_or("--concurrency 缺值")?
                    .parse()
                    .map_err(|_| "--concurrency 需為數字")?;
            }
            "--sleep-ms" => {
                i += 1;
                o.sleep_ms = args
                    .get(i)
                    .ok_or("--sleep-ms 缺值")?
                    .parse()
                    .map_err(|_| "--sleep-ms 需為數字")?;
            }
            "--help" | "-h" => o.cmd = "help".into(),
            "--version" | "-V" => o.cmd = "version".into(),
            other if other.starts_with("--") => return Err(format!("未知參數：{other}")),
            other => {
                if !cmd_set {
                    o.cmd = other.to_string();
                    cmd_set = true;
                } else {
                    return Err(format!("多餘的參數：{other}"));
                }
            }
        }
        i += 1;
    }
    if o.concurrency == 0 {
        o.concurrency = 1;
    }
    Ok(o)
}

fn help_text() -> String {
    format!(
        "TIANSHU YT 頻道蒐集系統（Z-01）v{VERSION}\n\
\n\
用法：\n\
  tianshu-zane collect [--config channels.json] [--out .]\n\
      [--only id1,id2] [--group tech_ai,news_finance] [--limit 15]\n\
      [--concurrency 1] [--sleep-ms 600]\n\
  tianshu-zane list [--config channels.json]\n\
  tianshu-zane version | help\n\
\n\
輸出：<out>/data/YYYY-MM-DD.jsonl（附加）＋ <out>/runs.jsonl（執行摘要）\n\
環境變數：TIANSHU_YT_RSS_BASE（預設 YouTube feeds/videos.xml）\n\
          TIANSHU_ENGINE_MAX_FILES（去重讀取天數，預設 7）\n"
    )
}

async fn cmd_list(opts: &Opts) -> Result<i32, String> {
    let cfg = config::load(&opts.config)?;
    let mut enabled = 0usize;
    let mut by_group: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    for c in &cfg.channels {
        if c.enabled() {
            enabled += 1;
        }
        *by_group.entry(c.group.as_str()).or_insert(0) += 1;
    }
    println!("頻道總數 {}（啟用 {}）", cfg.channels.len(), enabled);
    for (g, n) in &by_group {
        println!("  {g}: {n}");
    }
    for c in &cfg.channels {
        println!(
            "{}\t{}\t{}\t{}\t{}",
            if c.enabled() { "on " } else { "off" },
            c.id,
            c.group,
            c.name,
            c.channel_id
        );
    }
    Ok(0)
}

async fn cmd_collect(opts: &Opts) -> Result<i32, String> {
    let t_all = Instant::now();
    let cfg = config::load(&opts.config)?;
    let mut selected: Vec<Channel> = cfg
        .channels
        .iter()
        .filter(|c| c.enabled())
        .filter(|c| opts.only.is_empty() || opts.only.iter().any(|id| id == &c.id))
        .filter(|c| opts.groups.is_empty() || opts.groups.iter().any(|g| g == &c.group))
        .cloned()
        .collect();
    if selected.is_empty() {
        return Err("沒有可執行的頻道（檢查 channels.json 的 enabled／--only／--group）".into());
    }
    selected.sort_by(|a, b| a.id.cmp(&b.id));

    let data_dir = opts.out.join("data");
    std::fs::create_dir_all(&data_dir)
        .map_err(|e| format!("建立 {} 失敗：{e}", data_dir.display()))?;
    let max_files = std::env::var("TIANSHU_ENGINE_MAX_FILES")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(LOAD_KEYS_FILES);
    let mut keys: HashSet<String> = store::load_keys(&data_dir, max_files);

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| format!("建立 HTTP client 失敗：{e}"))?;

    let fetched_at = util::iso_now();
    let today = util::taipei_date();
    let sem = std::sync::Arc::new(Semaphore::new(opts.concurrency));
    let mut set: JoinSet<ChannelOutcome> = JoinSet::new();

    for ch in selected {
        let client = client.clone();
        let sem = sem.clone();
        let fetched_at = fetched_at.clone();
        let limit = opts.limit;
        let sleep_ms = opts.sleep_ms;
        set.spawn(async move {
            let out = {
                let _permit = sem.acquire_owned().await;
                collect::collect_channel(&client, &ch, &fetched_at, limit).await
            };
            if sleep_ms > 0 {
                tokio::time::sleep(Duration::from_millis(sleep_ms)).await;
            }
            out
        });
    }

    let mut outcomes: Vec<ChannelOutcome> = Vec::new();
    while let Some(res) = set.join_next().await {
        match res {
            Ok(o) => outcomes.push(o),
            Err(e) => eprintln!("[warn] 任務異常：{e}"),
        }
    }
    outcomes.sort_by(|a, b| a.id.cmp(&b.id));

    let mut fetched_total = 0usize;
    let mut new_docs: Vec<VideoDoc> = Vec::new();
    let mut skipped = 0usize;
    let mut ok = 0usize;
    let mut failed_ids: Vec<String> = Vec::new();
    for o in &outcomes {
        if o.ok {
            ok += 1;
            fetched_total += o.fetched;
            for d in &o.docs {
                if keys.insert(d.idempotency_key.clone()) {
                    new_docs.push(d.clone());
                } else {
                    skipped += 1;
                }
            }
        } else {
            let msg = o.error.clone().unwrap_or_else(|| "未知錯誤".into());
            failed_ids.push(format!("{}: {}", o.id, msg));
            eprintln!("[failed] {}（{}）：{}", o.id, o.name, msg);
        }
    }
    let inserted = store::append_docs(&data_dir, &today, &new_docs)?;
    let duration_ms = t_all.elapsed().as_millis() as u64;

    let run = RunSummary {
        run_at: fetched_at.clone(),
        date: today.clone(),
        duration_ms,
        channels: outcomes.len(),
        ok,
        failed: failed_ids.len(),
        failed_ids: failed_ids.clone(),
        fetched: fetched_total,
        inserted,
        skipped,
    };
    let _ = store::append_run(&opts.out.join("runs.jsonl"), &run);

    println!(
        "[zane] {} 頻道 {}（ok {}／failed {}）解析 {} 支、新增 {}、重複略過 {}、耗時 {:.1}s",
        fetched_at,
        outcomes.len(),
        ok,
        failed_ids.len(),
        fetched_total,
        inserted,
        skipped,
        duration_ms as f64 / 1000.0
    );
    for f in &failed_ids {
        println!("[zane] failed: {f}");
    }
    if ok == 0 {
        eprintln!("[zane] 全部頻道失敗");
        return Ok(1);
    }
    Ok(0)
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opts = match parse_args(&args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("參數錯誤：{e}\n\n{}", help_text());
            std::process::exit(2);
        }
    };
    let result = match opts.cmd.as_str() {
        "collect" => cmd_collect(&opts).await,
        "list" => cmd_list(&opts).await,
        "version" => {
            println!("tianshu-zane {VERSION}");
            Ok(0)
        }
        "help" => {
            print!("{}", help_text());
            Ok(0)
        }
        other => Err(format!("未知指令：{other}")),
    };
    match result {
        Ok(code) => std::process::exit(code),
        Err(e) => {
            eprintln!("錯誤：{e}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_defaults_and_flags() {
        let o = parse_args(&[]).unwrap();
        assert_eq!(o.cmd, "collect");
        assert_eq!(o.limit, 15);
        assert_eq!(o.concurrency, 1);
        assert_eq!(o.sleep_ms, 600);

        let o = parse_args(&[
            "collect".into(),
            "--only".into(),
            "tech_ai-01, news_finance-01".into(),
            "--group".into(),
            "tech_ai".into(),
            "--limit".into(),
            "5".into(),
            "--concurrency".into(),
            "2".into(),
            "--sleep-ms".into(),
            "0".into(),
        ])
        .unwrap();
        assert_eq!(
            o.only,
            vec!["tech_ai-01".to_string(), "news_finance-01".to_string()]
        );
        assert_eq!(o.groups, vec!["tech_ai".to_string()]);
        assert_eq!(o.limit, 5);
        assert_eq!(o.concurrency, 2);
        assert_eq!(o.sleep_ms, 0);
        assert!(parse_args(&["--bogus".into()]).is_err());
        assert!(parse_args(&["--limit".into()]).is_err());
    }

    #[test]
    fn concurrency_zero_becomes_one() {
        let o = parse_args(&["collect".into(), "--concurrency".into(), "0".into()]).unwrap();
        assert_eq!(o.concurrency, 1);
    }
}
