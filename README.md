# fs-core-objects

The object host of FreeSynergy, as ONE repo with crates: the object model (`fs-core-objects`, pure values, no store, no I/O), later the store and the host.

Moved (not copied) from `fs-kernel-objects` (crate `fs-core-objects`, main 8b7d535a). No `fs-kernel-*` and no `fs-lib-*` crate is allowed in this tree.

## Crates

1. `fs-core-objects`: the object model (pure values, no store, no I/O).
2. `fs-core-objects-text`: the words of FreeSynergy. the language chain (`chain`, `english`, `from_posix` over `Language` of `fs-object-language-tag`), `TextId`, `Args`, the `Words` trait and `Said`, the `DateNames` trait, the week start (`with_week_start`), and the live language: `LanguageChoice` (language and first weekday), `LanguageOwner` (numbers the changes), `LanguageWindow` (one window's view of the choice over the registry's live view) and `Follower` (rebuilds what a window derives from the language once per revision). Changing the language changes texts and date form in every open window without a restart; a window that missed an update shows English and names the refusal, never the old language as current. The only dependency is the leaf `fs-core-registry`.
3. `fs-format-mf2`: the texts as Unicode MessageFormat 2 behind `Words` (packed catalogs, ICU4X date names, the old compile-at-run-time way behind the feature `compile`).

AI participation: written with Claude (Anthropic).
