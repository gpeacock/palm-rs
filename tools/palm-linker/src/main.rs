use std::error::Error;
use std::fs;
use std::io;

use palm_linker::m68k_object_to_prc_with_empty_globals;
use palm_prc::FourCC;

const USAGE: &str = "Usage: palm-linker <input.o> <output.prc> [database-name] [creator-code]";

fn main() {
    if let Err(error) = run() {
        eprintln!("palm-linker: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() == 1 && matches!(args[0].as_str(), "-h" | "--help") {
        println!("{USAGE}");
        return Ok(());
    }
    if !(2..=4).contains(&args.len()) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, USAGE).into());
    }

    let database_name = args.get(2).map_or("Palm Rust", String::as_str);
    let creator_code = args.get(3).map_or("PLRS", String::as_str);
    let creator_bytes: [u8; 4] = creator_code.as_bytes().try_into().map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "creator code must be 4 ASCII bytes",
        )
    })?;
    if !creator_code.is_ascii() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "creator code must be 4 ASCII bytes",
        )
        .into());
    }

    let object = fs::read(&args[0])?;
    let prc = m68k_object_to_prc_with_empty_globals(
        &object,
        "start",
        database_name,
        FourCC::new(creator_bytes),
        std::iter::empty(),
    )?;
    fs::write(&args[1], &prc)?;
    println!("Wrote {} bytes to {}", prc.len(), args[1]);
    Ok(())
}
