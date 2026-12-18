//! `fg3-mcp`: an MCP server (stdio) for an FM3 and gen-3 preset files.
//!
//! The serial port is opened for each call and closed after it, so other
//! programs can use the unit between calls. Before a slot is overwritten
//! (write or store), its current content is exported to the backup folder.
//!
//! Environment: `FG3_PORT` (serial port; default: the first unit found),
//! `FG3_BACKUP_DIR` (default: `~/fm3-backups`).

mod rpc;
mod tools;

fn main() {
    rpc::serve(std::io::stdin().lock(), std::io::stdout().lock());
}
