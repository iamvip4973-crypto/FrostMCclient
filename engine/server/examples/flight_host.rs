//! A new world of Frost's own server for `experiments/horizon-bench`, until the input ends:
//! `flight_host <client.jar> <folder of engine/prepare> <folder for the world> <distance> <seed>`.

use frost_server::play::{News, Options, Server};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [jar, data, world, distance, seed] = &arguments[..] else { return Err("five arguments are needed".into()) };
    let server = Server::start(Options {
        jar: jar.into(),
        data: data.into(),
        world: world.into(),
        player: "Bench".into(),
        seed: seed.parse()?,
        buildings: true,
        mode: 1,
        difficulty: 2,
        hardcore: false,
        commands: true,
        distance: distance.parse()?,
        begin: || {},
    });
    match server.news.recv()? {
        News::Ready(port) => println!("Done ({port})"),
        News::Over(reason) => return Err(format!("it did not start: {reason:?}").into()),
    }
    std::io::copy(&mut std::io::stdin(), &mut std::io::sink())?;
    Ok(())
}
