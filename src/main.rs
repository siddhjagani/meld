use clap::Parser;
use meld::{cli::Cli, commands};

fn main() {
    if let Err(e) = commands::main_with(Cli::parse()) {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}
