# Vivo Settings icon provenance

The following internal `Shape` paths are converted from the vivo Settings vector resources of the installed OriginOS 6 system, unpacked from that system's own `Settings.apk`. Android `viewportWidth` / `viewportHeight`, `fillColor`, `android:tint`, and `cut` status are recorded; no shapes were invented for these entries. Output is scaled into this renderer's 28-unit box; original SVG `cut` / `add` `Part` composition is preserved where present.

| Renderer constant | Source resource | Original viewport | Original fill | Original tint | Cut |
|---|---|---|---|---|---|
| `VI_CLOCK` | `res/drawable/ic_clock_black_24dp.xml` | 24 × 24 | `#000000` | renderer ink / `colorControlNormal` in source | none |
| `VI_GEAR` | `res/drawable-*` → `ic_homepage_system_dashboard.xml` → `ic_settings_system_dashboard_expressive.xml` → `ic_settings_system_dashboard_filled.xml`; leaf `res/drawable/ic_settings_system_dashboard_filled.xml` | 960 × 960 | `@android:color/white` | `@color/homepage_system_foreground` | none |
| `VI_USB` | `res/drawable/ic_usb.xml` | 24 × 24 | `#ffffffff` | `@color/settingslib_materialColorOnSurfaceVariant` | none |

Additional verified vivo vectors inspected but not yet substituted:

- `ic_settings_24dp.xml`, viewport 24, full vivo gear.
- `ic_settings_wireless_filled.xml`, viewport 960, Wi-Fi filled; `ic_homepage_network.xml` → `ic_settings_wireless_expressive.xml`, tint `@color/homepage_network_foreground`.
- `ic_settings_about_device_filled.xml`, viewport 960; `ic_homepage_about.xml` → `ic_settings_about_device_expressive.xml`, tint `@color/homepage_about_foreground`.
- `ic_storage_filled.xml`, viewport 960; `ic_homepage_storage.xml` → `ic_storage_expressive.xml`, tint `@color/homepage_storage_foreground`.
- `ic_apps_filled.xml`, viewport 960; `ic_homepage_apps.xml` → `ic_apps_expressive.xml`, tint `@color/homepage_apps_foreground`.
- `ic_settings_display_filled.xml`, viewport 960; `ic_homepage_display.xml` → `ic_settings_display_expressive.xml`, tint `@color/homepage_display_foreground`.

`VI_GLOBE` and `VI_TERMINAL` are explicitly marked local fallbacks; no matching vivo Settings homepage vector was found.

**License/provenance status:** repository resource files are available for analysis; no separate vivo icon license grant or trademark clearance was found. Verify redistribution rights, attribution, and vivo Settings source licensing before publishing externally. No existing icons are removed.
