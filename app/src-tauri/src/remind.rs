//! Once a day, a notification for open tasks that are due today or late.
use crate::{db, state::AppState};
use anyhow::Result;
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;

pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut notified: Option<String> = None;
        let mut wait = std::time::Duration::from_secs(20);
        loop {
            tokio::time::sleep(wait).await;
            wait = std::time::Duration::from_secs(30 * 60);
            if let Err(e) = check(&app, &mut notified).await {
                eprintln!("hatırlatma: {e:#}");
            }
        }
    });
}

async fn check(app: &AppHandle, notified: &mut Option<String>) -> Result<()> {
    let state = app.state::<AppState>();
    let today = db::local_date(&state.db.lock().unwrap(), db::now_ms())?.0;
    if notified.as_deref() == Some(today.as_str()) {
        return Ok(());
    }
    // (text, due) of open tasks: from the account when signed in, else this computer's library.
    let server = state.settings.lock().unwrap().server.clone();
    let tasks: Vec<(String, String)> = match (server, crate::secrets::get("session")) {
        (Some(server), Some(token)) => reqwest::Client::new()
            .post(format!("{server}/api/rpc/all_tasks"))
            .bearer_auth(token)
            .timeout(std::time::Duration::from_secs(20))
            .json(&serde_json::json!({ "includeDone": false }))
            .send()
            .await?
            .error_for_status()?
            .json::<Vec<serde_json::Value>>()
            .await?
            .iter()
            .filter_map(|t| Some((t["text"].as_str()?.to_string(), t["due"].as_str()?.to_string())))
            .collect(),
        _ => db::all_tasks(&state.db.lock().unwrap(), false)?
            .into_iter()
            .filter_map(|t| Some((t.task.text, t.task.due?)))
            .collect(),
    };
    let Some(body) = reminder(&tasks, &today) else { return Ok(()) };
    app.notification().builder().title("Katip · görevler").body(body).show()?;
    *notified = Some(today);
    Ok(())
}

/// "Bugün son günü: 2 görev · 1 gecikmiş" and the first of them, or None when nothing is due.
fn reminder(tasks: &[(String, String)], today: &str) -> Option<String> {
    let due_today: Vec<_> = tasks.iter().filter(|(_, d)| d == today).collect();
    let late: Vec<_> = tasks.iter().filter(|(_, d)| d.as_str() < today).collect();
    let first = due_today.first().or(late.first())?;
    let mut parts = vec![];
    if !due_today.is_empty() {
        parts.push(format!("Bugün son günü: {} görev", due_today.len()));
    }
    if !late.is_empty() {
        parts.push(format!("{} gecikmiş", late.len()));
    }
    Some(format!("{}\n{}", parts.join(" · "), first.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_is_due() {
        let t = |text: &str, d: &str| (text.to_string(), d.to_string());
        let today = "2026-12-18";
        assert_eq!(reminder(&[t("a", "2026-12-19")], today), None);
        assert_eq!(reminder(&[t("a", "2026-12-17"), t("b", "2026-12-18")], today).unwrap(), "Bugün son günü: 1 görev · 1 gecikmiş\nb");
        assert_eq!(reminder(&[t("a", "2026-12-01")], today).unwrap(), "1 gecikmiş\na");
    }
}
