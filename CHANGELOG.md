# Changelog

Version = tag.

## 0.9.0
- Changed (AI help, Claude Sonnet 5.5): the store's own migration history of the old kernel (13 steps: the log rebuilt, words appended, columns added) is now one step for the tables in their final shape, the immutable-original trigger and the kind words; a new core has no old stores. The tables of the modules not moved yet (links, translations, parts, share choices) are not created.
- Changed (AI help, Claude Sonnet 5.5): the model crate `fs-object` uses `ObjectId` and `Revision` of fs-core-value (with its `serde` feature) instead of its own copies, so there is one id type. `ObjectId::new()` is the function `new_object_id()`; the ids no longer have `from_uuid` and `as_uuid` (use `ObjectId::from_bytes` and `as_bytes`).
- Added (AI help, Claude Sonnet 5.5): the store crate `fs-objects`, first slice, moved from `fs-kernel-objects` (v5 layer): typed tables and the registry of domains, the envelope of an object (revision, trash, hold, containment), the typed activity log with its stamp, read and list, and the unit of write. Changed on the move: the values are those of fs-core-value and fs-core-time, a person reference has `kind` and `frozen_copy` (columns `*_kind`, `*_frozen_copy`), a revision read back as 0 is a damaged row, the store has no v4 edge and no encrypted open.
- Moved (AI help, Claude Sonnet 5.5): the object model crate `fs-object` is now built here. It was moved, not copied, from `fs-kernel-objects` main 8b7d535a (with its composite objects, per-part share choices, the narrowing registry, opaque foreign parts under caps, and references between composites). No code change; `fs-kernel-objects` publishes no further `fs-object`. The compile-fail rows keep the `.stderr` files of the source (they pass on the CI toolchain).
