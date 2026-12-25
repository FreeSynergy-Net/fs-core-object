# Checklist fs-core-object

1. [x] Root: model crate `fs-object` moved from fs-kernel-objects main 8b7d535a (only the repository URL and the compiler-message `.stderr` files changed).
2. [ ] Store crate `fs-objects` moved (needs its value types from the contract crate of fs-core-connector / fs-core-time; no fs-kernel-types).
3. [ ] Host crate `fs-object-host` moved (sample references d1af34bb, shelf head 9ce0f045); serving layer on the new connector.
4. [ ] Texts: words, message format, text kind `fs-object-text`.
5. [ ] Deny row in CI: no `fs-kernel-*` / `fs-lib-*` in the crate tree.
