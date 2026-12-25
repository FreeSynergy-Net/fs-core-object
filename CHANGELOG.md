# Changelog

Version = tag.

## 0.9.0
- Added (AI help, Claude Sonnet 5.5): the store crate `fs-objects`, first slice, moved from `fs-kernel-objects` (v5 layer): typed tables and the registry of domains, the envelope of an object (revision, trash, hold, containment), the typed activity log with its stamp, read and list, and the unit of write. Changed on the move: the values are those of fs-core-value and fs-core-time, a person reference has `kind` and `frozen_copy` (columns `*_kind`, `*_frozen_copy`), a revision read back as 0 is a damaged row, the store has no v4 edge and no encrypted open.
- Moved (AI help, Claude Sonnet 5.5): the object model crate `fs-object` is now built here. It was moved, not copied, from `fs-kernel-objects` main 8b7d535a (with its composite objects, per-part share choices, the narrowing registry, opaque foreign parts under caps, and references between composites). No code change; `fs-kernel-objects` publishes no further `fs-object`. The compile-fail rows keep the `.stderr` files of the source (they pass on the CI toolchain).
