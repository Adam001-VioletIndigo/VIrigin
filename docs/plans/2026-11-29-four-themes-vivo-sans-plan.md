# Four-theme and Vivo Sans implementation plan

1. Add failing tests for ThemeId stability, dark derivation and settings migration/round-trip.
2. Implement ThemeId, four palettes/heroes, State/Action migration and ThemeId-based draw-cache keys.
3. Add failing picker interaction/layout tests, then implement the descriptor-driven 2 x 2 picker and all locale labels.
4. Add the exact Vivo Sans agreement as a source resource and ramdisk payload contract; update font metadata/attribution pages.
5. Extract the unmodified official Vivo Sans Bold candidate and verify hash, metadata and required glyph coverage.
6. Run focused host tests, locale build checks and preview compilation; review the dirty-worktree diff without resolving unrelated index conflicts.
7. Rebuild Android release binaries, measure ramdisk fit, and only if the recovery partition contract still fits, pack an unflashed image.
8. Verify embedded hashes, AVB, module count and slack; update the stage README, report and manifest with explicit evidence tiers.
