# Third-party software in Frost Native

Libraries the native client uses directly. `engine/Cargo.lock` has the exact versions and everything they bring along.

| Library | Licence | Used for |
|---|---|---|
| flate2 (miniz_oxide) | MIT or Apache-2.0 | Compressed packets |
| serde_json | MIT or Apache-2.0 | Minecraft's JSON files |
| wgpu, naga, pollster | MIT or Apache-2.0 | Graphics through Vulkan or Direct3D 12 |
| glow 0.18 | MIT, Apache-2.0 or Zlib | OpenGL, for shader packs only (crates.io, 2026-12-28) |
| winit | Apache-2.0 | Window, keyboard, mouse |
| glam, bytemuck | MIT or Apache-2.0 (bytemuck also Zlib) | Vectors and matrices, raw bytes for the graphics card |
| png | MIT or Apache-2.0 | Minecraft's textures, own pictures |
| zip | MIT | Reading Minecraft's jar |
| serde | MIT or Apache-2.0 | Frost's own settings files |
| kira, cpal | MIT or Apache-2.0 (cpal Apache-2.0) | Sound |
| symphonia (through kira) | MPL-2.0, used unchanged | Reading Ogg Vorbis. A release must say where its source is |
| ureq, native-tls | MIT or Apache-2.0 | Downloading resource packs of servers, with Windows' own TLS |
| sha1 | MIT or Apache-2.0 | Checking them |
| sha2 | MIT or Apache-2.0 | Checking files of Frost Discover |
| aes, cfb8, rsa, x25519-dalek, hmac, hkdf, getrandom | MIT or Apache-2.0 (x25519-dalek BSD-3-Clause) | Encrypted connections and signed chat (crates.io, 2026-12-29) |
| toml | MIT or Apache-2.0 | Reading what Forge and NeoForge mods say about themselves |
| image-webp | MIT or Apache-2.0 | Icons and screenshots in Frost Discover |
| base64 | MIT or Apache-2.0 | Reading where skins are (came with ureq already) |
| arboard (clipboard-win) | MIT or Apache-2.0 (BSL-1.0) | Clipboard |
| unicode-bidi | MIT or Apache-2.0 | The order of letters in Arabic and Hebrew |
| ab_glyph | Apache-2.0 | Letters of Frost's pages |
| windows-sys | MIT or Apache-2.0 | Local time, memory and processor use of Frost, an OpenGL context |
| Chakra Petch, IBM Plex Sans | OFL 1.1, texts in `engine/client/fonts` | Frost's pages and HUD |
| WebView2Loader (Microsoft) | BSD-3-Clause | The launcher's window. Next to the exe in builds with llvm-mingw |
| NSIS 3.13, nsis_tauri_utils 0.6.1 | zlib/libpng, MIT or Apache-2.0 | The installer. Tauri downloads them when a release is made and checks their hash |
| jni, libloading and others of `engine/alloy` | see `Cargo.lock` | Frost Alloy |

## Knowledge from other projects

No code was copied or translated, except that two parts of `engine/server` follow the MIT code named below closely. Their licence texts are in `THIRD_PARTY_NOTICES.md` and have to go with every release that contains that crate. These served as references:

| Source | Licence | For |
|---|---|---|
| Azalea 0.17.0+mc26.4 | MIT | Order and types of packet fields |
| Minecraft 26.4.1's data generator and public classes, called by our own program on the user's computer | Minecraft EULA | Ids, shapes, light values, entity models. The output is never distributed |
| misode's deepslate | MIT | How the files about land are read: covers, climates, and closely for water underground (`aquifer.rs`) |
| cubiomes | MIT | Closely for the rough borders of biomes (`Borders` in `biome.rs`) |
| Minecraft Wiki | CC BY-NC-SA 3.0 | Facts about behaviour, such as movement constants |
| "Advanced Cave Culling Algorithm" (Tommaso Checchi, 2014, public article) | not code | The idea of finding visible sections through their openings |
| Horizon 23f0a20 | LGPL-3.0-or-later | Benchmark only |

NeoForge and Forge (both LGPL-2.1) are not part of Frost. The client downloads their official installers when the player asks for it, and runs them unmodified (ADR-0047).

**Review of 2026-12-26.** All libraries of `engine/`, `launcher/` and `native/` allow our use: MIT, Apache-2.0, BSD, Zlib, ISC, Unlicense, BSL-1.0, CC0, Unicode-3.0, OFL-1.1 (fonts), and
MPL-2.0 (symphonia, triple_buffer, cssparser, selectors, dtoa-short, option-ext; unchanged). None is GPL or LGPL. `tools/release.mjs` writes the list and the texts for each release. Asked at
osv.dev for all 974 packages: no known vulnerability; unmaintained are ttf-parser, chrono, zbus_names, zvariant (the last two only on Linux). Frost itself is under GPL-3.0 (ADR-0065), which fits all of these.
