# API — taiwan-childcare

Base: `http://127.0.0.1:8934` · JSON unless noted · no key required (local only)

| Endpoint | Description |
|---|---|
| `GET /` | Bilingual web UI (zh-TW/English) with GIS map |
| `GET /api/health` | Status, counts, fetch time |
| `GET /api/institutions` | Search institutions (filters below) |
| `GET /api/summary` | Per-city aggregates incl. median monthly fee |
| `GET /api/revoked` | Revoked-license lists (Taoyuan/Taichung only) |
| `GET /api/subsidy` | Central subsidy estimate + reference table |
| `GET /api/sources` | Sources, privacy note, known unknowns |
| `GET /api/export.csv` | CSV export (same filters as institutions) |
| `POST /api/refresh` | Re-fetch upstream open data |
| `GET /manifest.webmanifest` | PWA manifest (bilingual name, original PNG icons) |
| `GET /sw.js` | Service worker: app-shell precache + API stale-while-revalidate |
| `GET /offline.html` | Bilingual offline fallback page |
| `GET /icons/icon-192.png` · `icon-512.png` · `icon-maskable-512.png` · `apple-touch-icon.png` | PWA icons |
| `GET /api/push/status` | Web Push status; `status=cannot_judge`, `enabled=false` when `VAPID_PUBLIC_KEY` is unset |
| `POST /api/push/subscribe` | Store a PushSubscription locally (https endpoint + keys); 503 `cannot_judge` when VAPID unset; never sends a push (`push_sent=false`) |
| `POST /api/push/unsubscribe` | Remove a stored subscription by `endpoint` |
| `GET /ogc` | OGC API - Features landing page |
| `GET /ogc/conformance` | OGC conformance classes |
| `GET /ogc/collections` | Collections: `preschool` (幼兒園), `nursery` (托嬰中心) |
| `GET /ogc/collections/{id}/items` | GeoJSON features (`limit`/`offset`/`bbox=lon,lat,lon,lat`/`q`/`city`/`town`) |
| `GET /ogc/collections/{id}/items/{fid}` | Single GeoJSON feature |
| `GET /wfs?service=WFS&version=2.0.0&request=GetCapabilities\|DescribeFeatureType\|GetFeature` | WFS 2.0 (`typeNames=childcare:preschool\|childcare:nursery`, `count`/`startIndex`/`bbox`, `outputFormat=application/geo+json` or GML default) |
| `GET /wms?service=WMS&version=1.3.0&request=GetCapabilities\|GetMap\|GetFeatureInfo` | WMS 1.3 point layers `preschool` (blue) / `nursery` (pink), `format=image/svg+xml\|image/bmp`, EPSG:4326 bbox is lat,lon, CRS:84 is lon,lat |

`/api/institutions` filters: `q` keyword, `city`, `kind=preschool|nursery`,
`type=公立|非營利|私立`, `quasi=1`, `penalty=1`, `max_fee` (TWD),
`min_capacity`, `limit` (default 200, max 2000).

Institution fields: `id, kind, name, city, town, type, address, phone,
capacity` (approved, not vacancy), `monthly_fee` (preschools; mirror field
before subsidy), `quasi_public` (term or empty=unknown/none), `active`,
`penalty_count, penalty_latest, penalty_laws, lat, lng`.
`penalty_count=0` = no record found, **not** safe. Owner/actor names and any
child/parent data are never present.

`/api/subsidy` params: `mode=allowance|nursery_public|nursery_quasi|
preschool_public|preschool_nonprofit|preschool_quasi`, `birth_order=1|2|3`,
`income=general|middle_low|low`. Returns `amount_twd` and `kind`
(`monthly_allowance|monthly_subsidy|parent_monthly_cap`) plus the full table.

OGC/WFS/WMS publish the same institution-level points only: owner/actor
names and child/parent data are never present. `penalty_count=0` means no
record found, **not** safe; `capacity` is approved capacity, **not** live
vacancy. Institutions without coordinates keep `geometry: null` in
GeoJSON/GML and render no WMS point; absence never means no institution
exists. Revoked-license lists have no coordinates and are not published
as a collection/layer.

PWA/Web Push: subscriptions live only in local `data/push_subscriptions.json`
(mode 600, gitignored), are never logged or returned, and this service
sends no notifications itself. Without `VAPID_PUBLIC_KEY`, push is
`cannot_judge` / not enabled and subscribe is refused — success is never
faked. Offline API responses served from cache may be stale; with no cache
the service worker returns 503 `cannot_judge`.

## 日夜主題／六語／本機 AI（批次 B）/ Theme, six languages, local AI

- Primer+Linear 日間／夜間切換（hh-theme-v1，附加 CSS/JS，不改原操作；地圖圖磚/canvas/狀態色維持原色，深色非全頁）。
- 六語 UI（繁中/English/日本語/한국어/Français/Deutsch，`?lang=ja|ko|fr|de`）：部分翻譯，僅主要文案，未譯處維持繁中/英文並於 UI 標示。
- 本機 AI：摘要/分類/問答/異常偵測/報告草稿，Ollama qwen 優先、信心<0.80或複雜才升級雲端（機密永不升級、無雲端金鑰 cannot_judge、高風險人工確認、負載與 90°C 溫度降載/延後、啟停閘門）。詳見 [docs/AI.md](docs/AI.md)。
- 證據：`GET /api/evidence`，未記錄逐筆來源為 cannot_judge，不代表安全。PMTiles：`GET /api/pmtiles` 目前 cannot_judge（writer 已納入、collection 未接線，絕不回空檔）。
- 離線行為見上方離線小節；主題/六語/AI 卡為本機附加資源，AI 推論需本機 Ollama，雲端升級需操作者自備金鑰（mode 600，勿入 repo）。
- 截圖缺口：`docs/screenshot.png` 為改版前畫面（未含日夜切換與 AI 卡），待實機重拍，未偽造新圖。
