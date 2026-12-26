# SKILL: taiwan-childcare

Query Taiwan nurseries/preschools (fees, approved capacity, penalty-record
aggregates, quasi-public status, subsidy estimates) from a local service.

- Base URL: `http://127.0.0.1:8934` (socket-activated, idle-exit 600s)
- Start if needed: `systemctl --user start taiwan-childcare.socket`
- Search: `GET /api/institutions?city=桃園市&kind=preschool&quasi=1&max_fee=5000`
- Summary: `GET /api/summary` · Revoked: `GET /api/revoked?q=...`
- Subsidy: `GET /api/subsidy?mode=nursery_quasi&birth_order=1&income=general`
- CSV: `GET /api/export.csv?city=桃園市`
- Refresh data: `POST /api/refresh`

Rules for agents:
- `penalty_count=0` means no record found, NEVER report an institution as safe.
- `capacity` is approved capacity, NEVER report it as live vacancy.
- Nursery fee/quasi-public unknowns stay unknown; do not guess.
- Never request or store child/parent personal data; institution fields only.
- Cite sources and the unofficial disclaimer; official announcements prevail.
