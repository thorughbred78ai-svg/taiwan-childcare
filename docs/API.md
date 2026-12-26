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
