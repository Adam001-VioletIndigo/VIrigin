# About image provenance

Both images are byte-for-byte copies of project-user-supplied source PNGs; no resampling or font/image modification was performed.

| Asset | Original source | Repository destination | Dimensions | Color | Bytes | SHA-256 |
|---|---|---|---:|---|---:|---|
| `Main_About.png` | the project's own `Main_About.png` | `resources/images/Main_About.png` (in this directory) | 1248 × 824 | RGBA, 8-bit | 577055 | `8f39219544eefe4ef8d40f4cd4a9e4e7cc66b6e9e10fca2139f29053e4382137` |
| `models/PD2141/2141_About.png` | the project's own `2141_About.png` | `resources/images/models/PD2141/2141_About.png` | 1248 × 824 | RGBA, 8-bit | 585890 | `43887a2c3613095d63f1e9438ba9216e3e05b6cc442a390b4e4992f3ece6c661` |

**Provenance/license status: UNVERIFIED.** No separate image license, attribution text, trademark clearance, or redistribution grant was found in the repository. Repository code licensing does not by itself establish image rights. Verify the image origin, permission, required attribution, and applicable license before external distribution.

Build-time selection: `Main_About.png` is the default. Conservative PD2141 detection or explicit per-model selection uses `models/PD2141/2141_About.png` when present and valid; missing/malformed per-model images fall back to `Main_About.png`. `SKYWARD_ABOUT_IMAGE` explicitly selects a strict PNG override.
