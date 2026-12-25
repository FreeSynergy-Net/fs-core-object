# Changelog

Version = tag.

## 0.9.0
- Moved (AI help, Claude Sonnet 5.5): the object model crate `fs-object` is now built here. It was moved, not copied, from `fs-kernel-objects` main 8b7d535a (with its composite objects, per-part share choices, the narrowing registry, opaque foreign parts under caps, and references between composites). No code change; `fs-kernel-objects` publishes no further `fs-object`. The compile-fail rows keep the `.stderr` files of the source (they pass on the CI toolchain).
