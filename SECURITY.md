# Security Policy

## Scope
Local-only service bound to `127.0.0.1:8934`. No accounts, no cookies, no
tracking, no child/parent data collection. Institution-level open data only;
owner/actor names are dropped at ingest.

## Reporting
Open a GitHub issue (do not include secrets or personal data) or contact the
maintainer HHHuang via GitHub. Please allow reasonable time for a fix before
public disclosure of exploitable details.

## Hardening in this repo
- Secret scanning + push protection + Dependabot enabled on GitHub.
- Release binary signed with cosign (see docs/SIGNING.md, cosign.pub).
- SBOM in docs/sbom.cdx.json; dependency audit in docs/AUDIT.md.
- No API keys required; upstream sources are keyless open data.
- Telegram example reads its token only from the environment and enforces a
  chat-ID whitelist; never commit a token.

## Supported version
Latest release only (v1.0.0).
