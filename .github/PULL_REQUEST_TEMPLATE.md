## Summary

Describe the app you are adding/updating/removing in `catalog/community.json` or the code change in this PR.

## Checklist

- [ ] App follows the unified Community standard (public open-source repo, root `shelf.json`, square PNG logo `128-512px` / `<= 512 KB`, setup installer registering **Open with** / `App Paths`, SHA-256 checksum)
- [ ] `python3 scripts/validate-catalog.py` passes locally
- [ ] Changes to `catalog/community.json`, `catalog/schema.json`, `catalog/manifest-schema.json`, or `scripts/validate-catalog.py` are approved by `@devDocs404` (`.github/CODEOWNERS`)
- [ ] `cargo test` passes locally
- [ ] `cargo clippy --all-targets -- -D warnings` passes with zero warnings
- [ ] No personal tokens, credentials, or local machine paths included
