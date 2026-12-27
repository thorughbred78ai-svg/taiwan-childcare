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
