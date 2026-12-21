mod api;
mod app_login;
mod card;
mod cli;
mod config;
mod img;
mod model;
mod profile;
mod recap;
mod theme;
mod util;
mod tui;

use clap::Parser;

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args = cli::Cli::parse();
    let cfg = config::Config::load();
    if let Some(cli::Cmd::Card(a)) = args.cmd {
        // Hot path: no HTTP client construction unless a network request is needed.
        if let Err(e) = card::run(cfg, a, args.json).await {
            eprintln!("error: {e:#}");
            std::process::exit(1);
        }
        return;
    }
    let client = match api::Client::new(cfg) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    };
    let res = match args.cmd {
        None | Some(cli::Cmd::Tui) => tui::run(client, args.tour).await,
        Some(cmd) => cli::run(client, cmd, args.json).await,
    };
    if let Err(e) = res {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}
