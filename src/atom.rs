//! 最小 Atom 解析器（只為 YouTube RSS：`feeds/videos.xml`）。
//!
//! 不引入外部 XML crate：自行切 token（標籤／文字／CDATA／註解／PI／DOCTYPE），
//! 解 5 個 XML 實體與數字實體，再以狀態機抽 feed 與 entry 欄位。
//! 命名空間前綴保留原樣（`yt:videoId`、`media:description`…），方便比對。

use serde::{Deserialize, Serialize};

/// 解析後的 RSS feed。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Feed {
    /// 頻道 canonical id（`yt:channelId`；自動補 `UC` 前綴）。
    pub channel_id: Option<String>,
    /// 頻道名稱。
    pub title: Option<String>,
    /// 影片條目（只保留有 `yt:videoId` 者）。
    pub entries: Vec<FeedEntry>,
}

/// 一則影片條目。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedEntry {
    /// YouTube videoId。
    pub video_id: String,
    /// 條目內的 `yt:channelId`（canonical）。
    pub channel_id: Option<String>,
    /// 標題（已 trim）。
    pub title: String,
    /// `link rel="alternate"` 的 href。
    pub link: Option<String>,
    /// 發布時間（原始 ISO 字串）。
    pub published: Option<String>,
    /// 更新時間（原始 ISO 字串）。
    pub updated: Option<String>,
    /// `media:description`。
    pub description: Option<String>,
    /// `media:statistics` 的 views（沒有或非數字則 None）。
    pub views: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Start {
        name: String,
        attrs: Vec<(String, String)>,
        empty: bool,
    },
    End {
        name: String,
    },
    Text(String),
}

fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos..];
        let Some(semi) = after.find(';') else {
            out.push_str(after);
            return out;
        };
        let ent = &after[1..semi];
        let decoded = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                u32::from_str_radix(&ent[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &after[semi + 1..];
            }
            None => {
                // 不認得的實體原樣保留
                out.push('&');
                rest = &after[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn find_tag_end(xml: &str, start: usize) -> Option<usize> {
    // 從 `<` 之後找 `>`，略過引號內的字元
    let bytes = xml.as_bytes();
    let mut quote: Option<u8> = None;
    let mut i = start + 1;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) => {
                if b == q {
                    quote = None;
                }
            }
            None => {
                if b == b'"' || b == b'\'' {
                    quote = Some(b);
                } else if b == b'>' {
                    return Some(i);
                }
            }
        }
        i += 1;
    }
    None
}

fn parse_attrs(rest: &str) -> Vec<(String, String)> {
    let mut attrs = Vec::new();
    let bytes = rest.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // 跳空白
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let name_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        let name = rest[name_start..i].to_string();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            if !name.is_empty() {
                attrs.push((name, String::new()));
            }
            continue;
        }
        i += 1; // '='
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let q = bytes[i];
        if q == b'"' || q == b'\'' {
            i += 1;
            let val_start = i;
            while i < bytes.len() && bytes[i] != q {
                i += 1;
            }
            let val = decode_entities(&rest[val_start..i.min(rest.len())]);
            attrs.push((name, val));
            if i < bytes.len() {
                i += 1; // closing quote
            }
        } else {
            let val_start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let val = decode_entities(&rest[val_start..i]);
            attrs.push((name, val));
        }
    }
    attrs
}

fn tokenize(xml: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let bytes = xml.as_bytes();
    let mut i = 0;
    let mut text_start = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if i > text_start {
            tokens.push(Token::Text(decode_entities(&xml[text_start..i])));
        }
        let rest = &xml[i..];
        if rest.starts_with("<!--") {
            match xml[i + 4..].find("-->") {
                Some(p) => i = i + 4 + p + 3,
                None => break,
            }
            text_start = i;
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            match xml[i + 9..].find("]]>") {
                Some(p) => {
                    tokens.push(Token::Text(xml[i + 9..i + 9 + p].to_string()));
                    i = i + 9 + p + 3;
                }
                None => break,
            }
            text_start = i;
            continue;
        }
        if rest.starts_with("<?") {
            match xml[i + 2..].find("?>") {
                Some(p) => i = i + 2 + p + 2,
                None => break,
            }
            text_start = i;
            continue;
        }
        if rest.starts_with("<!") {
            match find_tag_end(xml, i) {
                Some(end) => i = end + 1,
                None => break,
            }
            text_start = i;
            continue;
        }
        let Some(end) = find_tag_end(xml, i) else {
            break;
        };
        let inner = &xml[i + 1..end];
        if let Some(name) = inner.strip_prefix('/') {
            let name = name.trim();
            if !name.is_empty() {
                tokens.push(Token::End {
                    name: name.to_string(),
                });
            }
        } else {
            let empty = inner.ends_with('/');
            let body = if empty {
                &inner[..inner.len() - 1]
            } else {
                inner
            };
            let name_end = body.find(|c: char| c.is_whitespace()).unwrap_or(body.len());
            let name = body[..name_end].to_string();
            if !name.is_empty() {
                let attrs = parse_attrs(&body[name_end..]);
                tokens.push(Token::Start { name, attrs, empty });
            }
        }
        i = end + 1;
        text_start = i;
    }
    if text_start < xml.len() {
        let tail = &xml[text_start..];
        if !tail.trim().is_empty() {
            tokens.push(Token::Text(decode_entities(tail)));
        }
    }
    tokens
}

fn normalize_channel_id(s: &str) -> String {
    let t = s.trim();
    if t.starts_with("UC") {
        t.to_string()
    } else if t.is_empty() {
        String::new()
    } else {
        format!("UC{t}")
    }
}

fn attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

/// 解析 YouTube Atom feed。
///
/// 解析失敗（例如根本不是 XML）回 `Err`；空 feed 回傳沒有 entries 的 `Feed`。
pub fn parse_feed(xml: &str) -> Result<Feed, String> {
    if !xml.contains("<feed") {
        return Err("不是 Atom feed（找不到 <feed>）".to_string());
    }
    let tokens = tokenize(xml);
    let mut feed = Feed::default();
    let mut current: Option<FeedEntry> = None;
    let mut capture: Option<String> = None;
    let mut depth_ok = false;
    for tok in tokens {
        match tok {
            Token::Start {
                name,
                attrs,
                empty: _,
            } => match name.as_str() {
                "feed" => depth_ok = true,
                "entry" => {
                    current = Some(FeedEntry::default());
                    capture = None;
                }
                "yt:channelId" => {
                    capture = Some(name.clone());
                }
                "title" | "published" | "updated" | "media:description" => {
                    capture = Some(name.clone());
                }
                "yt:videoId" => {
                    if current.is_some() {
                        capture = Some(name.clone());
                    }
                }
                "link" => {
                    if attr(&attrs, "rel") == Some("alternate")
                        && let Some(href) = attr(&attrs, "href")
                        && let Some(e) = current.as_mut()
                        && e.link.is_none()
                    {
                        e.link = Some(href.to_string());
                    }
                }
                "media:statistics" => {
                    if let Some(e) = current.as_mut()
                        && let Some(v) = attr(&attrs, "views")
                    {
                        e.views = v.parse::<u64>().ok();
                    }
                }
                _ => {}
            },
            Token::Text(text) => {
                let Some(tag) = capture.as_deref() else {
                    continue;
                };
                if let Some(e) = current.as_mut() {
                    match tag {
                        "yt:videoId" => e.video_id.push_str(text.trim()),
                        "yt:channelId" => {
                            let s = text.trim();
                            if !s.is_empty() {
                                e.channel_id = Some(normalize_channel_id(s));
                            }
                        }
                        "title" => e.title.push_str(&text),
                        "published" => {
                            e.published = Some(text.trim().to_string());
                        }
                        "updated" => {
                            e.updated = Some(text.trim().to_string());
                        }
                        "media:description" => match e.description.as_mut() {
                            Some(d) => d.push_str(&text),
                            None => e.description = Some(text.to_string()),
                        },
                        _ => {}
                    }
                } else {
                    match tag {
                        "yt:channelId" => {
                            let s = text.trim();
                            if !s.is_empty() {
                                feed.channel_id = Some(normalize_channel_id(s));
                            }
                        }
                        "title" => match feed.title.as_mut() {
                            Some(t) => t.push_str(&text),
                            None => feed.title = Some(text),
                        },
                        _ => {}
                    }
                }
            }
            Token::End { name } => {
                if name == "entry" {
                    if let Some(mut e) = current.take() {
                        e.title = e.title.trim().to_string();
                        if !e.video_id.is_empty() {
                            feed.entries.push(e);
                        }
                    }
                    capture = None;
                } else if capture.as_deref() == Some(name.as_str()) {
                    capture = None;
                }
            }
        }
    }
    if !depth_ok {
        return Err("不是 Atom feed（找不到 <feed>）".to_string());
    }
    if let Some(t) = feed.title.as_mut() {
        *t = t.trim().to_string();
    }
    Ok(feed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns:yt="http://www.youtube.com/xml/schemas/2015" xmlns:media="http://search.yahoo.com/mrss/" xmlns="http://www.w3.org/2005/Atom">
 <link rel="self" href="http://www.youtube.com/feeds/videos.xml?channel_id=UC5nwNW4KdC0SzrhF9BXEYOQ"/>
 <id>yt:channel:5nwNW4KdC0SzrhF9BXEYOQ</id>
 <yt:channelId>5nwNW4KdC0SzrhF9BXEYOQ</yt:channelId>
 <title>TVBS NEWS</title>
 <link rel="alternate" href="https://www.youtube.com/channel/UC5nwNW4KdC0SzrhF9BXEYOQ"/>
 <entry>
  <id>yt:video:gm-jWE3lC5A</id>
  <yt:videoId>gm-jWE3lC5A</yt:videoId>
  <yt:channelId>UC5nwNW4KdC0SzrhF9BXEYOQ</yt:channelId>
  <title>🔴12/23【LIVE】A &amp; B &lt;新聞&gt; &#39;x&#39;</title>
  <link rel="alternate" href="https://www.youtube.com/watch?v=gm-jWE3lC5A"/>
  <published>2026-12-23T02:02:54+00:00</published>
  <updated>2026-12-23T02:03:01+00:00</updated>
  <media:group>
   <media:title>ignored</media:title>
   <media:content url="https://www.youtube.com/v/gm-jWE3lC5A?version=3" type="application/x-shockwave-flash" width="640" height="390"/>
   <media:thumbnail url="https://i4.ytimg.com/vi/gm-jWE3lC5A/hqdefault.jpg" width="480" height="360"/>
   <media:description><![CDATA[第一行 <b>不解析</b>
第二行]]></media:description>
   <media:community>
    <media:starRating count="10" average="5.00" min="1" max="5"/>
    <media:statistics views="123456"/>
   </media:community>
  </media:group>
 </entry>
 <entry>
  <yt:videoId>vid2</yt:videoId>
  <title>第二則</title>
  <link rel="alternate" href="https://www.youtube.com/watch?v=vid2"/>
  <published>2026-12-22T10:00:00+00:00</published>
  <!-- 註解 -->
  <media:group>
   <media:description>desc2</media:description>
  </media:group>
 </entry>
 <entry>
  <title>沒有 videoId 的條目應被略過</title>
 </entry>
</feed>"#;

    #[test]
    fn parses_feed_and_entries() {
        let f = parse_feed(SAMPLE).unwrap();
        assert_eq!(f.channel_id.as_deref(), Some("UC5nwNW4KdC0SzrhF9BXEYOQ"));
        assert_eq!(f.title.as_deref(), Some("TVBS NEWS"));
        assert_eq!(f.entries.len(), 2);
        let e = &f.entries[0];
        assert_eq!(e.video_id, "gm-jWE3lC5A");
        assert_eq!(e.channel_id.as_deref(), Some("UC5nwNW4KdC0SzrhF9BXEYOQ"));
        assert_eq!(e.title, "🔴12/23【LIVE】A & B <新聞> 'x'");
        assert_eq!(
            e.link.as_deref(),
            Some("https://www.youtube.com/watch?v=gm-jWE3lC5A")
        );
        assert_eq!(e.published.as_deref(), Some("2026-12-23T02:02:54+00:00"));
        assert_eq!(e.updated.as_deref(), Some("2026-12-23T02:03:01+00:00"));
        assert_eq!(
            e.description.as_deref(),
            Some("第一行 <b>不解析</b>\n第二行")
        );
        assert_eq!(e.views, Some(123456));
        let e2 = &f.entries[1];
        assert_eq!(e2.video_id, "vid2");
        assert_eq!(e2.title, "第二則");
        assert_eq!(e2.description.as_deref(), Some("desc2"));
        assert_eq!(e2.views, None);
        assert_eq!(e2.channel_id, None);
    }

    #[test]
    fn rejects_non_feed_input() {
        assert!(parse_feed("<html><body>hi</body></html>").is_err());
        assert!(parse_feed("not xml").is_err());
    }

    #[test]
    fn entity_decoding_covers_numeric_and_unknown() {
        assert_eq!(
            decode_entities("a &amp; b &#65; &#x42; &unknown; c"),
            "a & b A B &unknown; c"
        );
        assert_eq!(decode_entities("no entities"), "no entities");
    }
}
