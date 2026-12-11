# Skyward and VIrigin theme design

## Scope

Add four persistent UI themes without changing the page architecture:

- `skyward-light` (default)
- `skyward-dark`
- `virigin-light`
- `virigin-dark`

VIrigin is an OriginOS-inspired Skyward presentation, not a byte-for-byte copy of vivo software. The recovery remains usable offline and gains no runtime theme dependency.

## Runtime model

`ThemeId` is the only theme identity in `State`. Light/dark is derived through `ThemeId::is_dark()`. `Theme` carries the selected ID plus its palette, hero and metrics. Legacy `Theme::light` and `Theme::dark` remain equivalent to the two Skyward IDs where compatibility helps tests and callers.

The picker uses one ordered descriptor table to produce labels, previews, hit rectangles and actions. It lays out a 2 x 2 grid. Preview tiles render from each candidate theme's palette and hero tokens. Drawing caches key on `ThemeId`, not a light/dark boolean.

## Persistence

New settings JSON writes both:

- `theme`: one stable ID above
- `dark`: the derived compatibility projection

Read precedence is: known `theme`, legacy `dark`, then `skyward-light`. Unknown future theme strings are tolerated and fall back to `dark` without discarding any other settings. Old JSON continues to load unchanged.

## Visual tokens

Skyward Light and Dark retain their current tokens. VIrigin Light uses a restrained neutral background, white surfaces, vivo-style blue accent and softer translucent status/hero treatment. VIrigin Dark uses near-black neutral surfaces with the same blue family and preserved danger/contrast semantics. Layout metrics remain shared so theme switching cannot move controls.

## Vivo Sans and licensing

Use one unmodified official Chinese-capable Vivo Sans font file. Do not subset it, rewrite name tables, convert outlines or otherwise adapt it. The UI explicitly says it uses Vivo Sans, displays the font's embedded family/version/copyright metadata, and exposes the full supplied intellectual-property agreement. The same agreement is stored beside the font in the ramdisk.

The user selected the official static Bold file because the 44.4 MB variable font cannot fit the 96 MiB recovery partition. Static Bold gives the whole interface a deliberately heavier weight but cannot reproduce multiple variable weights; this limitation is documented. Packaging must fail rather than silently substitute or modify the font.

## Verification

Tests cover all four stable IDs, legacy and unknown settings migration, persistence precedence, four picker actions/rectangles, cache invalidation across same-lightness themes, and localized build parity. Android release binaries are rebuilt, then a new image is packed without flashing and checked for embedded binary/config/font/license hashes, module count, AVB digest and zero slack. Runtime boot, decryption, MTP, mounts, WLAN and theme visuals remain unproven until the user explicitly flashes the unlocked test device.
