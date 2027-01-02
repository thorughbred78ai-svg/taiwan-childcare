# Taiwan Childcare Finder — Fees, places and penalties in one place

<a id="english"></a>

> **Pain point:** Parents juggle scattered lists to compare preschools. This unifies childcare fees, approved places, quasi-public status, penalty records and subsidy estimates.

[English](#english) | [繁體中文](#zh-tw)

**One-line install:** `git clone https://github.com/thorughbred78ai-svg/taiwan-childcare && cd taiwan-childcare && cargo run --release → http://127.0.0.1:8934`

![screenshot](docs/screenshot.png)

**Ecosystem:** [Taiwan GIS AI](https://github.com/thorughbred78ai-svg/taiwan-gis-ai) · [Gov Data MCP](https://github.com/thorughbred78ai-svg/taiwan-gov-data-mcp) · [Showcase](https://thorughbred78ai-svg.github.io/)

---

<a id="zh-tw"></a>

# 台灣托育幼兒園查詢 taiwan-childcare

[![CI](https://github.com/thorughbred78ai-svg/taiwan-childcare/actions/workflows/ci.yml/badge.svg)](https://github.com/thorughbred78ai-svg/taiwan-childcare/actions/workflows/ci.yml)
![License: MIT OR Apache-2.0](https://img.shields.io/badge/License-MIT-green.svg)
![Rust](https://img.shields.io/badge/Rust-axum-orange.svg)
![Port](https://img.shields.io/badge/port-127.0.0.1%3A8934-blue.svg)

非官方開放資料工具（創作者 HHHuang，MIT）：查詢全台托嬰中心與幼兒園的
月平均收費、核定名額、準公共狀態、裁罰紀錄彙總與中央補助試算，
含 GIS 地圖、縣市彙總與 CSV 匯出。雙語介面（繁體中文 / English）。

![screenshot](docs/screenshot.png)

## 重要限制（先讀）

- 「未查得裁罰紀錄」**不代表安全**，只表示來源資料中查無紀錄。
- 核定名額**不是即時空缺**；即時空缺未以免金鑰方式公開，請向園所確認。
- 托嬰中心來源無收費與準公共欄位，顯示「未提供」，不推測。
- 撤銷/廢止立案名冊僅桃園、臺中以機讀格式開放；其他縣市查無不代表立案正常。
- 費用、名額、補助資格以主管機關與園所公告為準；地方加碼未含。
- **個資保護**：只用機構層級欄位；負責人/行為人姓名於匯入時丟棄，
  絕不蒐集兒童或家長資料。

## 資料來源（免金鑰，2026-12-26 實測）

| 資料 | 官方來源 | 取得方式 |
|---|---|---|
| 幼兒園基本資料/月費/核定名額/準公共/裁罰 | 全國教保資訊網（教育部） | kiang 開源鏡像（CC-BY 標示）`preschools.json`/`punish_all.json` |
| 托嬰中心/核定收托 | 兒童托育媒合平台（衛福部社家署） | kiang 開源鏡像（CC-BY 標示）`babycare.json` |
| 幼兒園名錄（交叉核對） | 政府資料開放平臺 dataset 6086（教育部統計處） | data.gov.tw |
| 撤銷/廢止立案名冊 | 桃園 25926 / 臺中 84059 | data.gov.tw 機讀檔 |
| 補助金額表 | 衛福部社家署、教育部、國發會人口對策 | 靜態表，標示日期 |

官方站（ap.ece.moe.edu.tw、ncwisweb.sfaa.gov.tw）無公開免金鑰 API，
故採 CC-BY 開源鏡像並標示出處；鏡像延遲時以官方站為準。

## 執行

```bash
cargo build --release
./target/release/taiwan-childcare   # http://127.0.0.1:8934
```

systemd socket activation（閒置 600 秒自動退出）：

```bash
cp systemd/taiwan-childcare.{socket,service} ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user enable --now taiwan-childcare.socket
```

環境變數：`IDLE_TIMEOUT_SECS`（預設 600，0 停用）、`DATA_DIR`（快取目錄）、`VAPID_PUBLIC_KEY`（Web Push 公鑰，未設定時推播未啟用）。

## API

見 [docs/API.md](docs/API.md)。主要端點：`/api/institutions`、`/api/summary`、
`/api/revoked`、`/api/subsidy`、`/api/export.csv`、`/api/sources`、`/api/health`。

## OGC / WFS / WMS

- 繁體中文：幼兒園（`preschool`，藍點）與托嬰中心（`nursery`，粉點）點位以
  OGC API - Features（`/ogc`、`/ogc/collections/{id}/items` GeoJSON）、
  WFS 2.0（`/wfs`，GeoJSON/GML）與 WMS 1.3（`/wms`，SVG/BMP、GetFeatureInfo）
  發布，可直接加入 QGIS。僅機構層級欄位；無裁罰紀錄不代表安全，核定名額
  不是即時空缺；無座標機構 GeoJSON 為 `geometry: null`、WMS 不繪點，
  缺點不代表機構不存在。撤銷名冊無座標，不發布為圖層。
- English: Preschool (`preschool`, blue) and nursery (`nursery`, pink) points
  are published via OGC API - Features (`/ogc`, GeoJSON items), WFS 2.0
  (`/wfs`, GeoJSON/GML) and WMS 1.3 (`/wms`, SVG/BMP + GetFeatureInfo) for
  direct use in QGIS. Institution-level fields only; no penalty record is
  not proof of safety and approved capacity is not live vacancy.

## PWA 離線與推播（v1.3.0）

- 繁體中文：可安裝 PWA（`manifest.webmanifest` 雙語名稱、原創 PNG icons，
  無外部 logo）。Service worker 預快取 app shell（首頁、離線頁、manifest、
  icons），同源 API GET 採 stale-while-revalidate；離線時顯示離線提示，
  快取資料可能不是最新。地圖圖磚與 CDN 為跨源、僅走網路，離線地圖可能空白。
  安裝：瀏覽器選單「安裝應用程式／加入主畫面」，或頁面出現安裝按鈕時點選。
  Web Push 為訂閱框架：`VAPID_PUBLIC_KEY` 未設定時狀態為
  `cannot_judge`／未啟用、訂閱被拒，絕不假造推播成功；設定後訂閱僅儲存於
  本機 `data/push_subscriptions.json`（600、gitignore），本服務不讀私鑰、
  不主動外送任何通知。PWA 需 HTTPS 或 localhost 等安全內容環境。金鑰產生與寄送端現況見 [docs/VAPID.md](docs/VAPID.md)。
- English: Installable PWA (bilingual `manifest.webmanifest`, original PNG
  icons, no external logo). The service worker precaches the app shell
  (home, offline page, manifest, icons) and serves same-origin API GETs
  stale-while-revalidate; an offline banner is shown and cached data may
  be stale. Map tiles/CDN are cross-origin and network-only, so the map
  may be blank offline. Install via the browser menu (Install app / Add
  to Home Screen) or the in-page install button when offered. Web Push
  is a subscription framework: without `VAPID_PUBLIC_KEY` the status is
  `cannot_judge` / not enabled and subscriptions are refused — no push
  success is ever faked. When configured, subscriptions are stored only
  in local `data/push_subscriptions.json` (mode 600, gitignored); this
  service reads no private key and sends no notifications itself. A PWA
  needs a secure context (HTTPS or localhost). Key generation and honest sender status: [docs/VAPID.md](docs/VAPID.md).

## 文件

[SKILL.md](SKILL.md) · [docs/API.md](docs/API.md) · [mcp/README.md](mcp/README.md) ·
[telegram/README.md](telegram/README.md) · [SECURITY.md](SECURITY.md) ·
[docs/BUILD.md](docs/BUILD.md) · [docs/PRIVACY.md](docs/PRIVACY.md) ·
[docs/SBOM.md](docs/SBOM.md) · [docs/AUDIT.md](docs/AUDIT.md) ·
[docs/SIGNING.md](docs/SIGNING.md)

---

# Taiwan Childcare & Preschool Finder (English)

Unofficial open-data tool by HHHuang (MIT): search nurseries and preschools
across Taiwan by city, sector, fee and approved capacity, with aggregated
penalty records, quasi-public status, a central-government subsidy estimator,
GIS map, per-city summary and CSV export. Bilingual UI (zh-TW / English).

Key limits: no penalty record found does **not** mean safe; approved capacity
is **not** live vacancy; nursery fees/quasi-public status are not in the source
and shown as unknown; revoked-license lists are machine-readable only for
Taoyuan and Taichung. Institution-level fields only — owner/actor names are
dropped at ingest and no child or parent data is ever collected.

Run: `cargo build --release && ./target/release/taiwan-childcare`
then open `http://127.0.0.1:8934`. See docs/API.md for endpoints.
Data: National ECEC network and childcare matching platform via kiang CC-BY
open mirrors, plus data.gov.tw datasets 6086/25926/84059. Unofficial;
official announcements prevail.

## 地圖引擎 / Map engine

- 繁體中文：互動地圖使用 MapLibre GL JS 4.7.1 與 OpenFreeMap 向量圖磚（OpenStreetMap 資料）；NLSC 臺灣通用電子地圖與 WMS 疊圖仍可切換。縮放、拖曳、popup 與搜尋行為維持不變；無資料或無法判讀時不標示安全。
- English: Interactive maps use MapLibre GL JS 4.7.1 with OpenFreeMap vector tiles (OpenStreetMap data); NLSC e-Map raster and WMS overlays remain switchable. Zoom, pan, popups and search are preserved; missing or cannot-judge data is never shown as safe.

## Bind address / 綁定位址

By default the server binds `127.0.0.1` on its default port. Set `PORT` to change the port, or `BIND_ADDR=host:port` to override the full bind address (e.g. `BIND_ADDR=127.0.0.1:9000`). If the address is already in use, the program prints an error and exits non-zero. Binding a non-loopback address exposes the service to your network — do so only intentionally.

預設綁定 `127.0.0.1` 與預設埠。可用 `PORT` 改埠，或以 `BIND_ADDR=host:port` 覆寫完整綁定位址（例如 `BIND_ADDR=127.0.0.1:9000`）。位址已被占用時，程式會印出錯誤並以非零狀態退出。綁定非 loopback 位址會將服務暴露於網路，請僅在有意為之時使用。

## 日夜主題／六語／本機 AI（批次 B）/ Theme, six languages, local AI

- Primer+Linear 日間／夜間切換（hh-theme-v1，附加 CSS/JS，不改原操作；地圖圖磚/canvas/狀態色維持原色，深色非全頁）。
- 六語 UI（繁中/English/日本語/한국어/Français/Deutsch，`?lang=ja|ko|fr|de`）：部分翻譯，僅主要文案，未譯處維持繁中/英文並於 UI 標示。
- 本機 AI：摘要/分類/問答/異常偵測/報告草稿，Ollama qwen 優先、信心<0.80或複雜才升級雲端（機密永不升級、無雲端金鑰 cannot_judge、高風險人工確認、負載與 90°C 溫度降載/延後、啟停閘門）。詳見 [docs/AI.md](docs/AI.md)。
- 證據：`GET /api/evidence`，未記錄逐筆來源為 cannot_judge，不代表安全。PMTiles：`GET /api/pmtiles` 目前 cannot_judge（writer 已納入、collection 未接線，絕不回空檔）。
- 離線行為見上方離線小節；主題/六語/AI 卡為本機附加資源，AI 推論需本機 Ollama，雲端升級需操作者自備金鑰（mode 600，勿入 repo）。
- 截圖缺口：`docs/screenshot.png` 為改版前畫面（未含日夜切換與 AI 卡），待實機重拍，未偽造新圖。
