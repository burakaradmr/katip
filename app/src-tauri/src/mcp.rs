//! `katip --mcp <katip.db>`: an MCP server over stdio, so Claude Desktop/Code can search
//! meetings, read summaries, transcripts and tasks, and add or tick off tasks. The Katip
//! server answers the same messages over HTTP (`/api/mcp`) for a signed-in library.
use crate::db;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::Path;

pub fn serve(db_path: &Path) -> anyhow::Result<()> {
    let conn = db::open(db_path)?;
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let Ok(msg) = serde_json::from_str::<Value>(&line?) else { continue };
        if let Some(reply) = handle(&conn, &msg) {
            writeln!(out, "{reply}")?;
            out.flush()?;
        }
    }
    Ok(())
}

/// One JSON-RPC message in, the reply out (None for notifications).
pub fn handle(conn: &Connection, msg: &Value) -> Option<Value> {
    let id = msg.get("id")?.clone();
    let p = &msg["params"];
    let result = match msg["method"].as_str().unwrap_or_default() {
        "initialize" => json!({
            "protocolVersion": p["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "katip", "version": env!("CARGO_PKG_VERSION") },
        }),
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools() }),
        "tools/call" => match call(conn, p["name"].as_str().unwrap_or_default(), &p["arguments"]) {
            Ok(text) => json!({ "content": [{ "type": "text", "text": text }] }),
            Err(e) => json!({ "content": [{ "type": "text", "text": format!("{e:#}") }], "isError": true }),
        },
        m => return Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("unknown method {m}") } })),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

fn tools() -> Value {
    let id = json!({ "type": "object", "properties": { "id": { "type": "string", "description": "Meeting id from search_meetings" } }, "required": ["id"] });
    json!([
        { "name": "search_meetings", "description": "List meetings, newest first. With query: full-text search in transcripts, titles and summaries.",
          "inputSchema": { "type": "object", "properties": {
              "query": { "type": "string" }, "limit": { "type": "integer", "default": 20 } } } },
        { "name": "get_meeting", "description": "A meeting's summary (markdown), notes, speakers, tasks, tags and chapters (its topics with start_ms, for long meetings).", "inputSchema": id },
        { "name": "get_transcript", "description": "A meeting's full transcript, one line per segment: [mm:ss] Speaker: text", "inputSchema": id },
        { "name": "list_tasks", "description": "Tasks from all meetings with their meeting title.",
          "inputSchema": { "type": "object", "properties": { "include_done": { "type": "boolean", "default": false } } } },
        { "name": "list_people", "description": "People named in the meetings: how many meetings each was in, when last (ms), open task count.",
          "inputSchema": { "type": "object", "properties": {} } },
        { "name": "add_task", "description": "Add a task to a meeting. Returns the new task id.",
          "inputSchema": { "type": "object", "properties": {
              "meeting_id": { "type": "string" }, "text": { "type": "string" },
              "due": { "type": "string", "description": "Deadline, YYYY-MM-DD" } }, "required": ["meeting_id", "text"] } },
        { "name": "set_task_due", "description": "Set or clear a task's deadline.",
          "inputSchema": { "type": "object", "properties": {
              "id": { "type": "string" }, "due": { "type": "string", "description": "YYYY-MM-DD; empty clears it" } }, "required": ["id"] } },
        { "name": "set_task_done", "description": "Mark a task done (or not done again).",
          "inputSchema": { "type": "object", "properties": {
              "id": { "type": "string", "description": "Task id from list_tasks or get_meeting" }, "done": { "type": "boolean", "default": true } }, "required": ["id"] } },
    ])
}

fn call(conn: &Connection, name: &str, a: &Value) -> anyhow::Result<String> {
    let id = || a["id"].as_str().ok_or_else(|| anyhow::anyhow!("id required"));
    Ok(match name {
        "search_meetings" => serde_json::to_string(&db::list_meetings(conn, a["query"].as_str(), None, a["limit"].as_i64().unwrap_or(20).clamp(1, 100))?)?,
        "get_meeting" => serde_json::to_string(&db::get_meeting(conn, id()?)?.ok_or_else(|| anyhow::anyhow!("no such meeting"))?)?,
        "get_transcript" => db::transcript(conn, id()?)?
            .iter()
            .map(|s| format!("[{:02}:{:02}] {}: {}", s.start_ms / 60_000, s.start_ms / 1000 % 60, s.speaker_name, s.text))
            .collect::<Vec<_>>()
            .join("\n"),
        "list_tasks" => serde_json::to_string(&db::all_tasks(conn, a["include_done"].as_bool().unwrap_or(false))?)?,
        "list_people" => serde_json::to_string(&db::people_overview(conn)?)?,
        "add_task" => {
            let m = a["meeting_id"].as_str().ok_or_else(|| anyhow::anyhow!("meeting_id required"))?;
            anyhow::ensure!(db::get_meeting(conn, m)?.is_some(), "no such meeting");
            let due = a["due"].as_str().filter(|d| !d.is_empty());
            // Checked first: a task added before a rejected date would be added again on retry.
            anyhow::ensure!(due.is_none() || db::valid_due(due).is_some(), "due must be YYYY-MM-DD");
            let task = db::add_task(conn, m, a["text"].as_str().unwrap_or_default())?;
            if due.is_some() {
                db::set_task_due(conn, &task, due)?;
            }
            task
        }
        "set_task_due" => {
            let due = a["due"].as_str().filter(|d| !d.is_empty());
            anyhow::ensure!(due.is_none() || db::valid_due(due).is_some(), "due must be YYYY-MM-DD");
            db::set_task_due(conn, id()?, due)?;
            "ok".into()
        }
        "set_task_done" => {
            db::set_task_done(conn, id()?, a["done"].as_bool().unwrap_or(true))?;
            "ok".into()
        }
        _ => anyhow::bail!("unknown tool {name}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speaks_mcp() {
        let conn = Connection::open_in_memory().unwrap();
        db::init(&conn).unwrap();
        db::create_meeting(&conn, "m1", "online", "a.wav").unwrap();
        let req = |method: &str, params: Value| handle(&conn, &json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params })).unwrap();

        assert_eq!(req("initialize", json!({ "protocolVersion": "2025-06-18" }))["result"]["serverInfo"]["name"], "katip");
        assert_eq!(req("tools/list", json!({}))["result"]["tools"].as_array().unwrap().len(), 8);
        assert_eq!(req("tools/call", json!({ "name": "list_people", "arguments": {} }))["result"]["content"][0]["text"], "[]");
        let call = |name: &str, args: Value| req("tools/call", json!({ "name": name, "arguments": args }))["result"].clone();
        let task = call("add_task", json!({ "meeting_id": "m1", "text": "Teklifi gönder" }))["content"][0]["text"].as_str().unwrap().to_string();
        assert_eq!(call("add_task", json!({ "meeting_id": "nope", "text": "x" }))["isError"], true);
        assert_eq!(call("set_task_due", json!({ "id": task, "due": "yarın" }))["isError"], true);
        call("set_task_due", json!({ "id": task, "due": "2026-12-19" }));
        assert!(call("list_tasks", json!({}))["content"][0]["text"].as_str().unwrap().contains("2026-12-19"));
        assert_eq!(call("set_task_done", json!({ "id": task })), json!({ "content": [{ "type": "text", "text": "ok" }] }));
        assert_eq!(call("set_task_done", json!({ "id": "nope" }))["isError"], true);
        assert!(call("list_tasks", json!({}))["content"][0]["text"].as_str().unwrap() == "[]", "done tasks are hidden");
        assert_eq!(call("add_task", json!({ "meeting_id": "m1", "text": "x", "due": "cuma" }))["isError"], true);
        assert!(call("list_tasks", json!({}))["content"][0]["text"].as_str().unwrap() == "[]", "a rejected date adds nothing");
        let r = req("tools/call", json!({ "name": "search_meetings", "arguments": {} }));
        assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("m1"));
        let r = req("tools/call", json!({ "name": "get_meeting", "arguments": { "id": "nope" } }));
        assert_eq!(r["result"]["isError"], true);
        assert!(handle(&conn, &json!({ "method": "notifications/initialized" })).is_none());
        assert_eq!(req("bogus", json!({}))["error"]["code"], -32601);
    }
}
