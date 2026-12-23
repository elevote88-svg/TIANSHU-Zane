//! 抓取（HTTP＋重試＋備援端點）與文件產生。

use crate::atom::{self, FeedEntry};
use crate::config::Channel;
use crate::store::VideoDoc;
use crate::util::normalize_date;
use sha2::{Digest, Sha256};
use std::time::Duration;

pub const DEFAULT_RSS_BASE: &str = "https://www.youtube.com/feeds/videos.xml";
pub const RETRY_DELAYS_MS: [u64; 2] = [1000, 2000];

#[derive(Debug, Clone)]
pub struct ChannelOutcome {
    pub id: String,
    pub name: String,
    pub ok: bool,
    pub fetched: usize,
    pub docs: Vec<VideoDoc>,
    pub error: Option<String>,
}

pub fn rss_base() -> String {
    std::env::var("TIANSHU_YT_RSS_BASE").unwrap_or_else(|_| DEFAULT_RSS_BASE.to_string())
}

pub fn sha256_hex(s: &str) -> String {
    let mut h = Sha256::new();
    h.update(s.as_bytes());
    hex::encode(h.finalize())
}

/// views 不入 hash（觀看數變動不應產生新版本）。
pub fn content_hash(title: &str, published_at: &str, description: &str) -> String {
    sha256_hex(&format!("{title}\n{published_at}\n{description}"))
}

pub fn idempotency_key(external_id: &str, content_hash: &str) -> String {
    sha256_hex(&format!("youtube\n{external_id}\n{content_hash}"))
}

pub fn item_id(key: &str) -> String {
    format!("itm_{}", &key[..16])
}

fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    s.chars().take(max_chars).collect()
}

/// 把 Atom 條目轉成 `items` 格式文件。
pub fn make_doc(channel: &Channel, entry: &FeedEntry, fetched_at: &str) -> Option<VideoDoc> {
    let video_id = entry.video_id.trim();
    if video_id.is_empty() {
        return None;
    }
    let title = truncate(entry.title.trim(), 500);
    if title.is_empty() {
        return None;
    }
    let url = entry
        .link
        .clone()
        .unwrap_or_else(|| format!("https://www.youtube.com/watch?v={video_id}"));
    let published_at = normalize_date(entry.published.as_deref().unwrap_or(""));
    let updated_at = normalize_date(entry.updated.as_deref().unwrap_or(""));
    let description = truncate(entry.description.as_deref().unwrap_or("").trim(), 20_000);
    let ch = content_hash(&title, &published_at, &description);
    let key = idempotency_key(video_id, &ch);
    Some(VideoDoc {
        id: item_id(&key),
        source: "youtube".to_string(),
        external_id: video_id.to_string(),
        channel_id: channel.channel_id.clone(),
        channel_name: channel.name.clone(),
        channel_group: channel.group.clone(),
        title,
        url,
        published_at,
        updated_at,
        description,
        views: entry.views,
        content_hash: ch,
        idempotency_key: key,
        fetched_at: fetched_at.to_string(),
        lang: channel.lang().to_string(),
        status: "fetched".to_string(),
    })
}

/// 抓文字（5xx／429 退避重試；404 等不重試）。
pub async fn fetch_text(client: &reqwest::Client, url: &str) -> Result<String, String> {
    let mut retry = 0usize;
    loop {
        match client.get(url).send().await {
            Ok(resp) => {
                let status = resp.status();
                if status.is_success() {
                    return resp.text().await.map_err(|e| format!("讀取回應失敗：{e}"));
                }
                let code = status.as_u16();
                let retryable = code == 429 || code >= 500;
                if retryable && retry < RETRY_DELAYS_MS.len() {
                    tokio::time::sleep(Duration::from_millis(RETRY_DELAYS_MS[retry])).await;
                    retry += 1;
                    continue;
                }
                return Err(format!("HTTP {code}"));
            }
            Err(e) => {
                if retry < RETRY_DELAYS_MS.len() {
                    tokio::time::sleep(Duration::from_millis(RETRY_DELAYS_MS[retry])).await;
                    retry += 1;
                    continue;
                }
                return Err(format!("連線失敗：{e}"));
            }
        }
    }
}

/// 抓單一頻道：主端點失敗時換 `playlist_id=UU…` 備援端點。
pub async fn collect_channel(
    client: &reqwest::Client,
    channel: &Channel,
    fetched_at: &str,
    limit: usize,
) -> ChannelOutcome {
    let base = rss_base();
    let urls = channel.rss_urls(&base);
    let mut last_err = String::new();
    for url in &urls {
        match fetch_text(client, url).await {
            Ok(xml) => match atom::parse_feed(&xml) {
                Ok(feed) => {
                    let fetched = feed.entries.len();
                    let docs: Vec<VideoDoc> = feed
                        .entries
                        .iter()
                        .take(limit)
                        .filter_map(|e| make_doc(channel, e, fetched_at))
                        .collect();
                    return ChannelOutcome {
                        id: channel.id.clone(),
                        name: channel.name.clone(),
                        ok: true,
                        fetched,
                        docs,
                        error: None,
                    };
                }
                Err(e) => {
                    last_err = format!("解析失敗：{e}");
                }
            },
            Err(e) => {
                last_err = e;
            }
        }
    }
    ChannelOutcome {
        id: channel.id.clone(),
        name: channel.name.clone(),
        ok: false,
        fetched: 0,
        docs: Vec::new(),
        error: Some(if last_err.is_empty() {
            "未知錯誤".to_string()
        } else {
            last_err
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel() -> Channel {
        Channel {
            id: "news_finance-01".into(),
            group: "news_finance".into(),
            name: "TVBS新聞".into(),
            channel_id: "UC5nwNW4KdC0SzrhF9BXEYOQ".into(),
            handle: "@TVBSNEWS01".into(),
            enabled: Some(true),
        }
    }

    fn entry() -> FeedEntry {
        FeedEntry {
            video_id: "gm-jWE3lC5A".into(),
            channel_id: Some("UC5nwNW4KdC0SzrhF9BXEYOQ".into()),
            title: "標題".into(),
            link: Some("https://www.youtube.com/watch?v=gm-jWE3lC5A".into()),
            published: Some("2026-12-23T02:02:54+00:00".into()),
            updated: Some("2026-12-23T02:03:01+00:00".into()),
            description: Some("描述".into()),
            views: Some(100),
        }
    }

    #[test]
    fn doc_is_stable_and_ignores_views() {
        let c = channel();
        let e = entry();
        let d1 = make_doc(&c, &e, "2026-12-23T03:00:00Z").unwrap();
        let mut e2 = e.clone();
        e2.views = Some(999);
        let d2 = make_doc(&c, &e2, "2026-12-23T04:00:00Z").unwrap();
        assert_eq!(d1.idempotency_key, d2.idempotency_key);
        assert_eq!(d1.id, d2.id);
        assert!(d1.id.starts_with("itm_"));
        assert_eq!(d1.id.len(), 20);
        assert_eq!(d1.source, "youtube");
        assert_eq!(d1.external_id, "gm-jWE3lC5A");
        assert_eq!(d1.channel_name, "TVBS新聞");
        assert_eq!(d1.lang, "zh-TW");
        assert_eq!(d1.status, "fetched");
        assert_eq!(d2.views, Some(999));
    }

    #[test]
    fn doc_changes_when_title_or_description_changes() {
        let c = channel();
        let e = entry();
        let d1 = make_doc(&c, &e, "t").unwrap();
        let mut e2 = e.clone();
        e2.title = "新標題".into();
        let d2 = make_doc(&c, &e2, "t").unwrap();
        assert_ne!(d1.idempotency_key, d2.idempotency_key);
        let mut e3 = e.clone();
        e3.description = Some("描述改了".into());
        let d3 = make_doc(&c, &e3, "t").unwrap();
        assert_ne!(d1.idempotency_key, d3.idempotency_key);
    }

    #[test]
    fn doc_requires_video_id_and_title() {
        let c = channel();
        let mut e = entry();
        e.video_id = "".into();
        assert!(make_doc(&c, &e, "t").is_none());
        let mut e = entry();
        e.title = "  ".into();
        assert!(make_doc(&c, &e, "t").is_none());
        let mut e = entry();
        e.link = None;
        let d = make_doc(&c, &e, "t").unwrap();
        assert_eq!(d.url, "https://www.youtube.com/watch?v=gm-jWE3lC5A");
    }
}
