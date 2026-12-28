#!/usr/bin/env bash
# Builds the experiment inside an existing Horizon checkout. Needs JAVA_HOME and
# `./gradlew -p engine/java stage`.
#   build.sh <horizon checkout> [cargo profile]
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
engine=$(cd "$here/../.." && { pwd -W 2>/dev/null || pwd; })
horizon=$(cd "$1" && pwd)
profile=${2:-release}
stage="$here/../../java/build/stage"
sep=:; [[ ${OS:-} == Windows_NT ]] && sep=';'

out="$here/build"
rm -rf "$out/classes" && mkdir -p "$out/classes"
loader=$(printf "%s$sep" "$stage"/loader/*.jar)
if [[ $sep == ';' ]]; then loader=$(cygpath -wp "$(printf '%s:' "$stage"/loader/*.jar)"); game=$(cygpath -w "$stage/game.jar"); else game="$stage/game.jar"; fi
"$JAVA_HOME/bin/javac" --release 21 -Xlint:all -Werror -encoding UTF-8 -cp "$loader$sep$game" \
	-d "$out/classes" "$here"/mod/dev/frostclient/engine/horizonprobe/*.java
cp "$here/mod/fabric.mod.json" "$out/classes/"
"$JAVA_HOME/bin/jar" --create --file "$out/horizon-probe.jar" -C "$out/classes" .

crate="$horizon/extras/frost-experiment"
mkdir -p "$crate/src"
cp "$here"/rust/src/*.rs "$crate/src/"
cp "$here"/rust/{build.rs,horizon-mod.toml} "$crate/"
sed "s|@FROST_ENGINE@|$engine|" "$here/rust/Cargo.toml" > "$crate/Cargo.toml"
grep -q '"extras/frost-experiment"' "$horizon/Cargo.toml" ||
	sed -i '0,/^members = \[/s||members = [\n    "extras/frost-experiment",|' "$horizon/Cargo.toml"
cd "$horizon"
# The other packages keep the features, and with them the compiled dependencies, of a normal build.
cargo build --profile "$profile" -j3 -p horizon-game -p horizon-ctl -p horizon-prepare -p horizon-server -p frost-horizon-experiment
