//! `opphub-mcp` — MCP stdio server exposing opphub to agents (thin
//! shell over `serve(&OpphubCatalog)`).

fn main() {
    let mut argv = std::env::args().skip(1);
    let Some("serve") = argv.next().as_deref() else {
        eprintln!("usage: opphub-mcp serve");
        std::process::exit(2);
    };
    tracing_subscriber_setup();
    std::process::exit(mcp_kit_core::serve(&opphub_mcp::OpphubCatalog));
}

/// Stderr-only diagnostics (stdout is the MCP transport; lib.rs:31 in
/// mcp-kit-core documents the lane split).
fn tracing_subscriber_setup() {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .init();
}
