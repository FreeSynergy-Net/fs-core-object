# Checklist fs-core-object

1. [x] Root: model crate `fs-object` moved from fs-kernel-objects main 8b7d535a (only the repository URL and the compiler-message `.stderr` files changed).
2. [ ] Store crate `fs-objects` moved (needs its value types from the contract crate of fs-core-connector / fs-core-time; no fs-kernel-types).
3. [ ] Host crate `fs-object-host` moved (sample references d1af34bb, shelf head 9ce0f045); serving layer on the new connector.
4. [ ] Texts: words, message format, text kind `fs-object-text`.
5. [ ] Deny row in CI: no `fs-kernel-*` / `fs-lib-*` in the crate tree.
6. [ ] Cards from the root review: K1 the `.stderr` files of the compile-fail rows are the bytes of the source, pass on the CI toolchain, and are regenerated on the CI toolchain when it changes; K2 `fs-kernel-objects` deletes `crates/fs-object` in the switch wave, no re-export; K3 the crate name `fs-object` is a bare `fs-<name>`: card for the one rename wave of the object repos; K4 pin the release tool's current main in the callers (card at the release tool).
7. [ ] The program-code check of the release tool calls this repo a program (the prefix `fs-core-` is missing in its naming scheme): card at the release tool.
