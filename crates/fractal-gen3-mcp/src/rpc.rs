//! JSON-RPC over stdio, one message per line, as MCP's stdio transport defines it.

use std::io::{BufRead, Write};

use serde_json::{Value, json};

use crate::tools;

const SERVER_NAME: &str = "fractal-gen3";
const LATEST_PROTOCOL: &str = "2025-06-18";

const INSTRUCTIONS: &str = "\
Controls a Fractal Audio FM3 over USB and edits gen-3 preset files (.syx).
Every device call waits for the unit's confirmation.
- Slots are 0-based, as on the unit's screen.
- fm3_write_preset and fm3_store_preset overwrite a slot: use them only when the user asked to save or write. \
The slot's previous content is backed up first; the result names the backup file.
- Offline edits (preset_edit, preset_transplant_amp) write a new file and never touch the unit.
- Live parameters have names (preset_params); fm3_set_param takes display values. Live ids are not stored column numbers.";

/// Reads requests until stdin closes.
pub fn serve(input: impl BufRead, mut output: impl Write) {
    for line in input.lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(msg) => handle(&msg),
            Err(e) => Some(error(Value::Null, -32700, &format!("parse error: {e}"))),
        };
        if let Some(reply) = reply {
            let _ = writeln!(output, "{reply}");
            let _ = output.flush();
        }
    }
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn result(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// Answers a request; notifications (no id) get no answer.
pub fn handle(msg: &Value) -> Option<Value> {
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    let id = msg.get("id").cloned()?;
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    Some(match method {
        "initialize" => {
            let version = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or(LATEST_PROTOCOL);
            result(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION") },
                    "instructions": INSTRUCTIONS,
                }),
            )
        }
        "ping" => result(id, json!({})),
        "tools/list" => result(id, json!({ "tools": tools::list() })),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            match tools::call(name, &args) {
                Some(Ok(value)) => result(
                    id,
                    json!({
                        "content": [{ "type": "text", "text": serde_json::to_string_pretty(&value).unwrap() }],
                        "isError": false,
                    }),
                ),
                Some(Err(e)) => result(
                    id,
                    json!({ "content": [{ "type": "text", "text": e }], "isError": true }),
                ),
                None => error(id, -32602, &format!("unknown tool {name}")),
            }
        }
        _ => error(id, -32601, &format!("method not found: {method}")),
    })
}
