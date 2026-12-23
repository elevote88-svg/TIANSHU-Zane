# TIANSHU-Zane｜天樞 YT 頻道蒐集系統（Z-01）

> 對應 TIANSHU 主系統模組 04「影音取得與媒體處理」的 **B1 影片清單**：把 41 個已驗證 YouTube 頻道的新片，透過官方 RSS（Atom）抓進來、去重、寫成 `items` 格式的 JSONL。
> 後續 B2 字幕／ASR、B3 關鍵幀／OCR、B4–B6 分析與知識庫在 TIANSHU 主系統（private）處理。

## 頻道清單

`channels.json`：**41 個 verified 頻道**（取自 TIANSHU `config/channels_resolved.json`）

| 組別 | 數量 | 內容 |
|---|---|---|
| `news_finance` | 14 | TVBS、東森、三立、民視、中天、年代、壹電視、華視、公視、寰宇、台視等新聞／財經頻道 |
| `tech_ai` | 13 | 零度解說、泛科學院、程序員御風、技術爬爬蝦、木子AI研究所、廠長Whycall、Papaya 電腦教室、Oh That AJ、WOW哥Insight、小天攝影、吳可、FUN科技、Gitcovery |
| `extra` | 14 | 曲博、電獺少女、PanSci、TechNews、數位時代、INSIDE、M觀點、股癌 Gooaye、財經M平方、游庭皓的財經皓角、AI Explained、Two Minute Papers、Matt Wolfe、Linus Tech Tips |

（`感观实验室` 為 `needs_manual`，待光華確認後再補。）

## 抓取方式

- 主端點：`https://www.youtube.com/feeds/videos.xml?channel_id=UC…`
- 備援端點（主端點 5xx 時）：`…?playlist_id=UU…`
- 5xx／429 退避重試（1s、2s）；單一頻道失敗不影響其他頻道，下輪自動補。
- 每頻道間隔 **600ms**、並行 1（YouTube RSS 對密集請求敏感，實測 80ms 間隔會大量 503）。
- 解析：自寫 Atom tokenizer（`yt:videoId`、`media:description`、`media:statistics views`、`published`、`updated`）。
- `views` 不入 `content_hash`（觀看數變動不產生新版本）。

## 排程（GitHub Actions）

- `.github/workflows/collect.yml`：每 **3 小時的 :37**（台灣時間 03:37、06:37、09:37…）自動執行；也可手動 `Run workflow`（可填 `only`／`group`）。
- 抓完把 `data/YYYY-MM-DD.jsonl` 與 `runs.jsonl` 自動 commit、push 到 **`data` 分支**。

## 輸出格式

`data/YYYY-MM-DD.jsonl` 每行一支影片（對應主系統 `items` 表）：

```json
{"id":"itm_ec98efb358e0868d","source":"youtube","external_id":"98CP1J9C4rY","channel_id":"UCq8Xi8muhehxRMIK76I1jog","channel_name":"曲博科技教室","channel_group":"extra","title":"…","url":"https://www.youtube.com/watch?v=98CP1J9C4rY","published_at":"2026-12-22T12:15:10+00:00","updated_at":"2026-12-22T15:48:04+00:00","description":"…","views":9199,"content_hash":"…","idempotency_key":"…","fetched_at":"2026-12-23T07:28:32Z","lang":"zh-TW","status":"fetched"}
```

- `content_hash = sha256(title + "\n" + published_at + "\n" + description)`
- `idempotency_key = sha256("youtube\n" + external_id + "\n" + content_hash)`；`id = "itm_" + 前 16 碼`
- 去重：執行時讀最近 7 天 jsonl 建索引。
- `runs.jsonl`：`run_at`、`date`、`duration_ms`、`channels`、`ok`、`failed`、`failed_ids`、`fetched`、`inserted`、`skipped`。

## 本機執行

```bash
cargo build --release --locked
./target/release/tianshu-zane collect --config channels.json --out out
./target/release/tianshu-zane collect --config channels.json --out out --group news_finance --limit 10
./target/release/tianshu-zane list --config channels.json
```

參數：`--only`（頻道 id，逗號分隔）、`--group`（`news_finance`／`tech_ai`／`extra`）、`--limit`（每頻道最多收幾支，預設 15）、`--concurrency`（預設 1）、`--sleep-ms`（預設 600）。

## 實測（2026-12-23）

- 41 頻道、並行 1、間隔 600ms：約 **45–60 秒**（無 503 時）。
- 首次實測（並行 3）：14 頻道成功、27 頻道瞬時 503（YouTube RSS 偶發全體 503，之後恢復）；已把預設改為並行 1，並保留 `playlist_id` 備援與退避。

## 目錄

```
src/main.rs       CLI 與排程（collect／list）
src/config.rs     channels.json 與 RSS URL（主／備援）
src/atom.rs       Atom 解析器（YouTube feeds/videos.xml）
src/collect.rs    HTTP 抓取、重試、VideoDoc 產生
src/store.rs      data/*.jsonl 去重與附加、runs.jsonl
src/util.rs       時間日期工具
channels.json     頻道清單（41）
.github/workflows/collect.yml
```

## 授權

MIT
