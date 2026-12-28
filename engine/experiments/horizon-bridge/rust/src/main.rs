//! Horizon's game with the experiment registered as a built-in mod.

mod blocks;
mod natives;
mod probe;

static GAME_IDENTITY: [u8; horizon_game::GAME_IDENTITY.len()] = horizon_game::GAME_IDENTITY;

fn main() {
    horizon_game::run_main(|| {
        std::hint::black_box(&GAME_IDENTITY);
        horizon_game::register_builtin_mod(horizon_game::BuiltinMod {
            built: mod_api::__private::native::BuiltMod {
                id: probe::ID,
                version: "0.0.1",
                side: mod_api::Side::Server,
            },
            manifest_toml: include_str!("../horizon-mod.toml"),
            entry: || mod_api::ModEntry::new(probe::ID, Box::new(probe::Probe::default())),
            legacy_preferences: |_, _, _| {},
        });
        horizon_game::main();
    });
}
