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
