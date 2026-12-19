## Summary

Describe the app you are adding to `catalog/community.json` or the code change in this PR.

## Checklist

- [ ] App is open source with public Windows releases on GitHub (if modifying `catalog/community.json`)
- [ ] `catalog/community.json` validates cleanly against `catalog/schema.json`
- [ ] Changes to `catalog/community.json` or `catalog/schema.json` are approved by `@devDocs404` (`.github/CODEOWNERS`)
- [ ] `cargo test` passes locally
- [ ] `cargo clippy --all-targets -- -D warnings` passes with zero warnings
- [ ] No personal tokens, credentials, or local machine paths included
