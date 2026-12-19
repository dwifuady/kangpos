use std::path::PathBuf;
use std::sync::Arc;

use kangpos_core::http::HttpState;
use kangpos_core::storage::DatabaseManager;

mod protocol;
mod server;
mod tools;

struct CliArgs {
    db_path: Option<PathBuf>,
    read_only: bool,
    show_help: bool,
    show_version: bool,
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<CliArgs, String> {
    let mut parsed = CliArgs {
        db_path: None,
        read_only: false,
        show_help: false,
        show_version: false,
    };

    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--db" => {
                let path = iter
                    .next()
                    .ok_or_else(|| "Missing path after --db".to_string())?;
                parsed.db_path = Some(PathBuf::from(path));
            }
            "--read-only" => parsed.read_only = true,
            "--version" | "-V" => parsed.show_version = true,
            "--help" | "-h" => parsed.show_help = true,
            other => {
                return Err(format!("Unknown argument: {other}"));
            }
        }
    }

    Ok(parsed)
}

fn print_help() {
    println!(
        "kangpos-mcp {}\n\
         Model Context Protocol (MCP) stdio server for KangPos.\n\n\
         USAGE:\n\
         \tkangpos-mcp [OPTIONS]\n\n\
         OPTIONS:\n\
         \t--db <path>    Open a specific SQLite database instead of the default KangPos database\n\
         \t--read-only    Expose only read-only inspection tools (disable authoring & execution)\n\
         \t-V, --version  Print version information\n\
         \t-h, --help     Print help information",
        env!("CARGO_PKG_VERSION")
    );
}

#[tokio::main]
async fn main() {
    let args = match parse_args(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(err) => {
            eprintln!("kangpos-mcp: {err}");
            eprintln!("Run 'kangpos-mcp --help' for usage.");
            std::process::exit(2);
        }
    };

    if args.show_help {
        print_help();
        return;
    }

    if args.show_version {
        println!("kangpos-mcp {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    let db = match args.db_path {
        Some(path) => DatabaseManager::new(path),
        None => DatabaseManager::open_default(),
    };
    let db = match db {
        Ok(db) => Arc::new(db),
        Err(err) => {
            eprintln!("kangpos-mcp: failed to open database: {err}");
            std::process::exit(1);
        }
    };

    let http = Arc::new(HttpState::default());
    let server = Arc::new(server::McpServer::new(db, http, args.read_only));
    if let Err(err) = server.run_stdio().await {
        eprintln!("kangpos-mcp: stdio error: {err}");
        std::process::exit(1);
    }
}
