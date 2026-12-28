# Horizon bridge experiment (N0.1)

Connects Frost's N0 bridge to a world of [Horizon](https://github.com/horizon-rust/horizon). Results and limits:
`docs/native/HORIZON_BRIDGE_EXPERIMENT.md`. It is not part of the `engine/` workspace and not built by CI.

`rust/` is compiled into Horizon's executable and uses its interface, so treat this folder's Rust code as
LGPL-3.0-or-later. No Horizon source is copied here.

```bash
git clone https://github.com/horizon-rust/horizon && git -C horizon checkout 23f0a20629692a6792e9888ddd54365dddf8aead
./gradlew -p engine/java stage                      # JAVA_HOME = JDK 25
engine/experiments/horizon-bridge/build.sh horizon  # adds one crate to that checkout, then builds
```

Prepare the game files the way Horizon's README says. Then start `frost-horizon-experiment` like `horizon-client`, with
`JAVA_HOME` set, `%JAVA_HOME%\bin\server` on `PATH` and `FROST_MODS` naming `build/horizon-probe.jar`. Place a gold block
in the overworld to run the probe.
