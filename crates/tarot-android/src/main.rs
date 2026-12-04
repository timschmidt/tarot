use clap::{Parser, Subcommand};
use std::{fs::File, path::PathBuf};
use tarot_android::apk::Apk;

#[derive(Parser)]
#[command(version, about = "Run Android apps in Lepton containers")]
struct Options {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Describe an app package without installing it.
    Info { apk: PathBuf },
}

fn main() -> anyhow::Result<()> {
    match Options::parse().command {
        Command::Info { apk } => {
            let apk = Apk::read(File::open(apk)?)?;
            println!("{}", serde_json::to_string_pretty(&apk.info)?);
            println!("icon: {:?} bytes", apk.icon.map(|icon| icon.len()));
        }
    }
    Ok(())
}
