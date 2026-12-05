//! cnstream-server binary entry point.

use clap::Parser;

fn main() {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
    if let Err(err) = rt.block_on(async {
        let cli = cnstream_server::cli::Cli::parse();
        cnstream_server::run(cli).await
    }) {
        eprintln!("fatal: {err}");
        std::process::exit(2);
    }
}
