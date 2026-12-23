//! 頻道設定（`channels.json`）。

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ChannelsConfig {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub generated_at: String,
    #[serde(default)]
    pub note: String,
    pub channels: Vec<Channel>,
}

fn default_version() -> u32 {
    1
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Channel {
    pub id: String,
    #[serde(default)]
    pub group: String,
    pub name: String,
    pub channel_id: String,
    #[serde(default)]
    pub handle: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

impl Channel {
    pub fn enabled(&self) -> bool {
        self.enabled.unwrap_or(true)
    }

    pub fn lang(&self) -> &'static str {
        match self.group.as_str() {
            "tech_ai" => "zh-CN",
            _ => "zh-TW",
        }
    }

    /// 主端點（`channel_id=UC…`）＋備援端點（`playlist_id=UU…`）。
    pub fn rss_urls(&self, base: &str) -> Vec<String> {
        let cid = self.channel_id.trim();
        let mut urls = vec![format!("{base}?channel_id={cid}")];
        if let Some(rest) = cid.strip_prefix("UC")
            && !rest.is_empty()
        {
            urls.push(format!("{base}?playlist_id=UU{rest}"));
        }
        urls
    }
}

pub fn load(path: &Path) -> Result<ChannelsConfig, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("讀不到設定檔 {}：{e}", path.display()))?;
    let cfg: ChannelsConfig =
        serde_json::from_str(&text).map_err(|e| format!("設定檔 JSON 解析失敗：{e}"))?;
    Ok(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(cid: &str, group: &str) -> Channel {
        Channel {
            id: "tech_ai-01".into(),
            group: group.into(),
            name: "測試".into(),
            channel_id: cid.into(),
            handle: "@x".into(),
            enabled: None,
        }
    }

    #[test]
    fn builds_primary_and_fallback_urls() {
        let c = ch("UC5nwNW4KdC0SzrhF9BXEYOQ", "news_finance");
        let urls = c.rss_urls("https://www.youtube.com/feeds/videos.xml");
        assert_eq!(urls.len(), 2);
        assert_eq!(
            urls[0],
            "https://www.youtube.com/feeds/videos.xml?channel_id=UC5nwNW4KdC0SzrhF9BXEYOQ"
        );
        assert_eq!(
            urls[1],
            "https://www.youtube.com/feeds/videos.xml?playlist_id=UU5nwNW4KdC0SzrhF9BXEYOQ"
        );
        let weird = ch("XYZ", "extra");
        assert_eq!(weird.rss_urls("b").len(), 1);
    }

    #[test]
    fn lang_by_group() {
        assert_eq!(ch("UC1", "news_finance").lang(), "zh-TW");
        assert_eq!(ch("UC1", "tech_ai").lang(), "zh-CN");
        assert!(ch("UC1", "extra").enabled());
    }
}
