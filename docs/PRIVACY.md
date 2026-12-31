# Privacy

- No child or parent data is collected, requested, stored or transmitted.
- Institution-level open data only (name, city/town, address, phone,
  approved capacity, fee, quasi-public term, aggregated penalty counts).
- Owner / person-in-charge names and penalty actor names present in upstream
  mirrors are dropped at ingest and never written to cache or served.
- No accounts, cookies, analytics or third-party trackers in the service.
  The web UI loads MapLibre GL JS and NLSC map tiles from their CDNs in the browser.
- Subsidy estimation is stateless; inputs are not logged or stored.
- Cache file `data/cache.json` contains only the institution fields above.
- Telegram example: token from environment only, chat whitelist enforced.
- PWA: the service worker caches the app shell and same-origin API GET
  responses in the browser only; map tiles/CDN are network-only.
- Web Push subscriptions (endpoint + keys), when `VAPID_PUBLIC_KEY` is
  configured, are stored only in local `data/push_subscriptions.json`
  (mode 600, gitignored), never logged, returned, or sent anywhere by
  this service. Without the key, push is `cannot_judge` and nothing is stored.

## Personal data protection (hh-pii-v1, hh-spec-v5)
- Collect nothing by default; keep the data inventory in this file current (fields/purpose/source/retention/deletion; unknown retention = `cannot_judge`, never assumed safe). Follow `docs/PERSONAL-DATA-PROTECTION.md`: zero-trust API (authn + object-level authz per request, deny by default, fail closed 503 `cannot_judge` when keys unconfigured, bind 127.0.0.1 default), rate limit + cumulative anomaly detection against low-and-slow scraping, bulk-export caps and kill switch, DLP scan/redact before logs/AI prompts/exports/errors/commits (`scripts/check_pii.py`, values never printed), mask personal data in UI/logs, keys in env files mode 600, confidential/personal/unknown never to cloud AI. One clean scan never proves safe.
- 預設不蒐集個資；資料清冊（欄位／目的／來源／保留／刪除）須保持最新，未知保留期 = `cannot_judge`。依 `docs/PERSONAL-DATA-PROTECTION.md` 執行 API 零信任、限流與累積量異常偵測、出口 DLP 掃描遮蔽；機密／個資／未知永不送雲端 AI；單一掃描乾淨不代表安全。
