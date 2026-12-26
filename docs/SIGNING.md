# Release signing (cosign)

Release artifacts (`taiwan-childcare` binary + `SHA256SUMS`) are signed with
cosign. The public key is `cosign.pub` in this repo; the private key is kept
offline by the maintainer and never committed.

Verify:

```bash
cosign verify-blob --key cosign.pub --bundle taiwan-childcare.bundle taiwan-childcare
sha256sum -c SHA256SUMS
```
