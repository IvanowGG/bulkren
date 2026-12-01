use bulkren::cli::{Cli, run};
use clap::Parser;
use colored::Colorize;

fn main() {
    match run(Cli::parse()) {
        Ok(code) => std::process::exit(code),
        Err(err) => {
            eprintln!("{} {err:#}", "error:".red().bold());
            std::process::exit(2);
        }
    }
}
