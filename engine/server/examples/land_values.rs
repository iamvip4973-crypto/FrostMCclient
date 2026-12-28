//! Compares the functions with what Minecraft gave: `land_values <client.jar> <seed> <file>`, each line of the file
//! `@<name> <a value for each of PLACES>`.

use std::path::Path;

use frost_server::land::density::{Functions, Memory};
use frost_server::land::random::Random;
use frost_server::land::rules::Rules;

const PLACES: [[i32; 3]; 4] = [[-192, -43, -228], [1000, 60, -3000], [195, 80, -125], [-77777, 10, 4321]];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rules = Rules::open(Path::new(&args[0])).unwrap();
    let mut functions = Functions::new(Random::new(args[1].parse().unwrap()).fork());
    for line in std::fs::read_to_string(&args[2]).unwrap().lines() {
        let Some(line) = line.strip_prefix('@') else { continue };
        let mut parts = line.split(' ');
        let name = parts.next().unwrap();
        let theirs: Vec<f64> = parts.map(|v| v.parse().unwrap()).collect();
        let id = match functions.read(&rules, &name.into()) {
            Ok(id) => id,
            Err(e) => {
                println!("?? {name}: {e}");
                continue;
            }
        };
        let mut memory = Memory::new(&functions);
        let ours = PLACES.map(|p| functions.at(id, p, &mut memory));
        let far = ours.iter().zip(&theirs).map(|(a, b)| (a - b).abs() / b.abs().max(0.001)).fold(0.0, f64::max);
        println!("{} {name} {far:.1e} {ours:.5?} {theirs:.5?}", if far < 1e-4 { "ok" } else { "!!" });
    }
}
