//! Horizon's own link arguments: its executables need a larger stack than the default.
#[path = "../../packaging/executable_link.rs"]
mod executable_link;

fn main() {
    let var = |name| std::env::var(name).unwrap_or_default();
    for arg in executable_link::arguments(
        &var("CARGO_CFG_TARGET_OS"),
        &var("CARGO_CFG_TARGET_ENV"),
    ) {
        println!("cargo:rustc-link-arg-bins={arg}");
    }
}
