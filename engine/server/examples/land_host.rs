//! Makes land for a Minecraft server that `FrostServer.java` runs, until the input ends. For tests without the client.
//! `land_host <client.jar> <climate.json>` prints what the server's environment needs as `FROST_LAND`.

use frost_server::host::Host;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut arguments = std::env::args_os().skip(1);
    let (Some(jar), Some(climate)) = (arguments.next(), arguments.next()) else {
        return Err("land_host <client.jar> <climate.json>".into());
    };
    // For tests on one computer, so nobody needs to be kept out.
    let host = Host::start(jar.into(), climate.into(), [7; 16], || {})?;
    println!("{} {}", host.port, "07".repeat(16));
    std::io::copy(&mut std::io::stdin(), &mut std::io::sink())?;
    Ok(())
}
