# Dependency audit

Method: `cargo audit` against the RustSec advisory DB at release time, plus
Dependabot alerts on GitHub. Result for v1.0.0 is recorded in the release
notes; any advisory found must be fixed or explicitly risk-accepted here
before release. No known-vulnerable dependency is shipped silently.

v1.0.0 (2026-12-26): `cargo audit` scanned 60 crate dependencies against
1,691 RustSec advisories — no vulnerabilities found.
