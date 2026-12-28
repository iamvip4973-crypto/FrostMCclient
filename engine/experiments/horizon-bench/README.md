# Horizon benchmark (N0.1)

Results: `docs/native/HORIZON_BENCHMARKS.md`. `runs.json` holds the 64 flights that count (16 launches, 4 scenes).
With Frost: `docs/native/FROST_BENCHMARKS.md`, `frost-runs.json` (20 launches) and `frost-mods-runs.json` (5 launches, with and without Java mods), `frost-light-runs.json` and `frost-vsync-runs.json` (before and after ADR-0048).
The setup `frost-old` runs the client in `FROST_OLD` with the server as it was before ADR-0048. `VSYNC=1` leaves VSync on.

`bench.py <out> <render distance> <rounds> [setups]` drives `tools/perf_bench.py` of a Horizon checkout in `../horizon`, with
the client in `clean/` and the jars of `mods.json` in `mods/`, all next to the script. Copy this folder to a scratch place first.
It needs Windows and `JAVA_HOME` = JDK 25. Nothing of Minecraft is in here.

`analyse.mjs <out> runs.json` computes the figures of each flight, `table.mjs [file]` the averages with 95% confidence intervals.

The setup `frost` starts `frost-client --flight` and Minecraft's server, and counts both. It needs `FROST_MINECRAFT` (a `.minecraft` with 26.4.1) and
`JAVA_HOME`. Start Frost once by hand with `--folder <.local/perf-bench/frost-client>` first, because it reads Minecraft only the first time.
`HIDDEN=1 NOISE=100 TRIES=1` tries it without a visible window; such numbers are no results.

The setup `frost-mods` adds Fabric API and the mod in `FROST_TEST_MOD`, and counts the hidden Minecraft too. It also needs `FROST_LIBRARIES` (Minecraft's libraries). Frost reads
new mods once, which takes longer than the flight waits: start it once by hand with `--folder <.local/perf-bench/frost-client-mods>`, those mods and any `--server` first.

The setup `frost-own` runs the world by Frost's own server: `cargo build --release -p frost-server --example flight_host` first. It needs `FROST_JAR` (Minecraft's client jar) and `FROST_DATA` (a folder made by
`engine/prepare`). Results: `frost-own-runs.json`.
