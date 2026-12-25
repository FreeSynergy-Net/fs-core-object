# Checklist fs-core-object

1. [x] Root: model crate `fs-object` moved from fs-kernel-objects main 8b7d535a (only the repository URL and the compiler-message `.stderr` files changed).
2. [x] Store crate `fs-objects`, first slice moved from fs-kernel-objects (v5 layer): typed tables, the registry of domains, the envelope (revision, trash, hold, containment), the typed activity log, the stamp, read and list, the unit of write. Values come from fs-core-value, fs-core-time; the finding type `Problem` is local until fs-core-code holds it.
3. [ ] Host crate `fs-object-host` moved (sample references d1af34bb, shelf head 9ce0f045); serving layer on the new connector.
4. [ ] Texts: words, message format, text kind `fs-object-text`.
5. [ ] Deny row in CI: no `fs-kernel-*` / `fs-lib-*` in the crate tree.
6. [ ] Cards from the root review: K1 the `.stderr` files of the compile-fail rows are the bytes of the source, pass on the CI toolchain, and are regenerated on the CI toolchain when it changes; K2 `fs-kernel-objects` deletes `crates/fs-object` in the switch wave, no re-export; K3 the crate name `fs-object` is a bare `fs-<name>`: card for the one rename wave of the object repos; K4 pin the release tool's current main in the callers (card at the release tool).
7. [ ] The program-code check of the release tool calls this repo a program (the prefix `fs-core-` is missing in its naming scheme): card at the release tool.
9. [ ] Store slice left out on purpose (not needed by the first cases), to move on touch: `check` (typed row checks with rules), `feed`, `links`, `translation`, `original` and files, `undo`, `shares`, `slots` (they need the model crate on the new value types), `setting`, encrypted open (`KeyProvider`), existing-file adoption, the v4 bridge (dropped, not moved).
10. [ ] Date, local date-time, zone and attendee values are not in the log or the column kinds yet (they wait for fs-core-time to hold `Date` and `LocalDateTime`, and for a home of `Zone` and `Attendee`); the column kinds keep `Local` and `Date` as integers.
11. [x] The model crate `fs-object` uses `ObjectId` and `Revision` of fs-core-value (feature `serde`); its own copies are gone. It keeps `ActivityId` and the small factory `new_object_id`.
14. [ ] The compile-fail rows (`trybuild`) build a project outside the repo: with a dependency on the `freesynergy` registry it needs `CARGO_REGISTRIES_FREESYNERGY_INDEX` (and, until the crates are published, a `[patch]` in the workspace manifest); check that CI gives it.
12. [x] The store's own migration history (13 steps of the old kernel) is ONE first step for the tables plus two data steps (the immutable original, the kind words); the tables of the left-out modules (links, translations, parts, share choices) come back with their modules.
13. [ ] `Problem` moves to fs-core-code when it holds the field finding.
15. [ ] Before personal data goes into the store: write down the decision for encryption at rest (re-add the encrypted open, or name its replacement); the first slice opens without it.
16. [ ] One id factory: the model's `new_object_id` and the store's `new_id` become one.
17. [ ] The turso pin stays an exact version as a named exception.
18. [ ] The old `fs-kernel-objects` stops publishing `fs-objects` and deletes the moved store in its switch wave.
