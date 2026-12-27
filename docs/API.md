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
