# SKILL: taiwan-childcare

Query Taiwan nurseries/preschools (fees, approved capacity, penalty-record
aggregates, quasi-public status, subsidy estimates) from a local service.

- Base URL: `http://127.0.0.1:8934` (socket-activated, idle-exit 600s)
- Start if needed: `systemctl --user start taiwan-childcare.socket`
- Search: `GET /api/institutions?city=桃園市&kind=preschool&quasi=1&max_fee=5000`
- Summary: `GET /api/summary` · Revoked: `GET /api/revoked?q=...`
- Subsidy: `GET /api/subsidy?mode=nursery_quasi&birth_order=1&income=general`
- CSV: `GET /api/export.csv?city=桃園市`
- PWA: `GET /manifest.webmanifest`, `GET /sw.js`, `GET /offline.html`; push status `GET /api/push/status` (`cannot_judge` when `VAPID_PUBLIC_KEY` unset; subscriptions stored locally only, never sent by this service)
- Refresh data: `POST /api/refresh`
- OGC API - Features: `GET /ogc/collections` (`preschool`/`nursery`), `GET /ogc/collections/{id}/items?bbox=lon,lat,lon,lat&limit=100` (GeoJSON)
- WFS 2.0: `GET /wfs?service=WFS&version=2.0.0&request=GetFeature&typeNames=childcare:preschool&outputFormat=application/geo+json`
- WMS 1.3: `GET /wms?service=WMS&version=1.3.0&request=GetMap&layers=preschool,nursery&crs=CRS:84&bbox=118,21,122.1,26.5&width=800&height=600&format=image/svg+xml`

Rules for agents:
- `penalty_count=0` means no record found, NEVER report an institution as safe.
- `capacity` is approved capacity, NEVER report it as live vacancy.
- Nursery fee/quasi-public unknowns stay unknown; do not guess.
- Never request or store child/parent personal data; institution fields only.
- Cite sources and the unofficial disclaimer; official announcements prevail.
