# MCP integration — taiwan-childcare

This service exposes a plain local HTTP JSON API; wrap it as MCP tools:

| MCP tool | HTTP call |
|---|---|
| `childcare_search` | `GET /api/institutions?city=&kind=&q=&quasi=&penalty=&max_fee=&min_capacity=` |
| `childcare_summary` | `GET /api/summary` |
| `childcare_revoked` | `GET /api/revoked?q=` |
| `childcare_subsidy` | `GET /api/subsidy?mode=&birth_order=&income=` |
| `childcare_sources` | `GET /api/sources` |
| `childcare_ogc_collections` | `GET /ogc/collections` (`preschool`/`nursery` GeoJSON via `/ogc/collections/{id}/items`) |

Example tool definition:

```json
{
  "name": "childcare_search",
  "description": "Search Taiwan nurseries/preschools. penalty_count=0 is not proof of safety; capacity is approved capacity, not live vacancy.",
  "inputSchema": {"type": "object", "properties": {
    "city": {"type": "string"}, "kind": {"enum": ["preschool", "nursery"]},
    "q": {"type": "string"}, "quasi": {"type": "boolean"},
    "max_fee": {"type": "integer"}, "min_capacity": {"type": "integer"}}}
}
```

Base URL `http://127.0.0.1:8934`; socket activation starts it on first call.
Never pass child/parent personal data to these tools.
