use std::fs;
use std::path::PathBuf;

use serde::Serialize;
use tauri::{Manager, State};

#[derive(Debug, Serialize, Clone)]
struct ChatResult {
    content: String,
    reasoning: String,
}

struct Store {
    dir: PathBuf,
}

fn data_path(store: &State<Store>) -> PathBuf {
    store.dir.join("data.json")
}

#[tauri::command]
fn app_info() -> String {
    format!("身体志 桌面版 {}", env!("CARGO_PKG_VERSION"))
}

#[tauri::command]
fn read_data(store: State<'_, Store>) -> Result<Option<String>, String> {
    let path = data_path(&store);
    match fs::read_to_string(&path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
fn write_data(store: State<'_, Store>, payload: String) -> Result<(), String> {
    let path = data_path(&store);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&path, payload).map_err(|e| e.to_string())
}

#[tauri::command]
fn backup_data(store: State<'_, Store>) -> Result<String, String> {
    let path = data_path(&store);
    let content = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let stamp = chrono_local_stamp();
    let backup = store.dir.join(format!("data-backup-{}.json", stamp));
    fs::write(&backup, content).map_err(|e| e.to_string())?;
    Ok(backup.to_string_lossy().into_owned())
}

fn chrono_local_stamp() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    // 简单 UTC 时间戳，仅用于文件名排序；不依赖额外的日期库
    let days = secs / 86400;
    let rem = secs % 86400;
    format!("{:08}-{:02}{:02}", days, rem / 3600, (rem % 3600) / 60)
}

fn auth_header_value(key: &str, mode: &str) -> String {
    match mode {
        "none" => String::new(),
        "x-api-key" => format!("x-api-key: {}", key),
        "api-key" => format!("api-key: {}", key),
        _ => format!("Authorization: Bearer {}", key),
    }
}

// 对齐前端 normBase：为空用官方地址，缺 /v1 时补上
fn normalize_base(raw: &str) -> String {
    let mut b = raw.trim().trim_end_matches('/').to_string();
    if b.is_empty() {
        return "https://api.deepseek.com".to_string();
    }
    if !b.starts_with("http://") && !b.starts_with("https://") {
        b = format!("https://{}", b);
    }
    if b.ends_with("/v1") {
        return b;
    }
    // 只有根路径才补 /v1，保留带自定义路径的接口
    let no_scheme = b.split_once("://").map(|x| x.1).unwrap_or(&b);
    if !no_scheme.contains('/') || b.split_once("://").is_none() {
        format!("{}/v1", b)
    } else {
        b
    }
}

#[tauri::command]
async fn ai_chat(
    base: String,
    key: String,
    model: String,
    auth: String,
    messages: Vec<serde_json::Value>,
    stream: bool,
) -> Result<ChatResult, String> {
    let url = format!("{}/chat/completions", normalize_base(&base));
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(180))
        .build()
        .map_err(|e| e.to_string())?;

    let mut req = client.post(&url).header("Content-Type", "application/json");
    let header = auth_header_value(&key, &auth);
    if !header.is_empty() {
        let mut parts = header.splitn(2, ": ");
        let name = parts.next().unwrap_or("").to_string();
        let value = parts.next().unwrap_or("").to_string();
        req = req.header(name, value);
    }

    let body = serde_json::json!({
        "model": if model.trim().is_empty() { "deepseek-flash" } else { &model },
        "messages": messages,
        "stream": stream,
        "temperature": 0.5
    });

    let res = req.json(&body).send().await.map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        let status = res.status();
        let text = res.text().await.unwrap_or_default();
        return Err(format!("请求失败（{}）：{}", status, &text[..text.len().min(300)]));
    }

    if stream {
        use futures_util::StreamExt;
        let mut content = String::new();
        let mut reasoning = String::new();
        let mut byte_stream = res.bytes_stream();
        let mut buf = String::new();
        while let Some(chunk) = byte_stream.next().await {
            let chunk = chunk.map_err(|e| e.to_string())?;
            buf.push_str(&String::from_utf8_lossy(&chunk));
            while let Some(pos) = buf.find('\n') {
                let line = buf[..pos].to_string();
                buf = buf[pos + 1..].to_string();
                let l = line.trim();
                if !l.starts_with("data:") { continue; }
                let payload = l[5..].trim();
                if payload == "[DONE]" { continue; }
                if let Ok(j) = serde_json::from_str::<serde_json::Value>(payload) {
                    if let Some(d) = j.get("choices").and_then(|c| c.get(0)).and_then(|c| c.get("delta")) {
                        if let Some(r) = d.get("reasoning_content").and_then(|v| v.as_str()) {
                            reasoning.push_str(r);
                        }
                        if let Some(c) = d.get("content").and_then(|v| v.as_str()) {
                            content.push_str(c);
                        }
                    }
                }
            }
        }
        Ok(ChatResult { content, reasoning })
    } else {
        let j: serde_json::Value = res.json().await.map_err(|e| e.to_string())?;
        let msg = j.get("choices").and_then(|c| c.get(0)).and_then(|c| c.get("message"));
        let content = msg.and_then(|m| m.get("content")).and_then(|v| v.as_str()).unwrap_or("").to_string();
        let reasoning = msg.and_then(|m| m.get("reasoning_content")).and_then(|v| v.as_str()).unwrap_or("").to_string();
        Ok(ChatResult { content, reasoning })
    }
}

#[tauri::command]
async fn fetch_models(base: String, key: String, auth: String) -> Result<Vec<String>, String> {
    let url = format!("{}/models", normalize_base(&base));
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())?;
    let mut req = client.get(&url);
    let header = auth_header_value(&key, &auth);
    if !header.is_empty() {
        let mut parts = header.splitn(2, ": ");
        let name = parts.next().unwrap_or("").to_string();
        let value = parts.next().unwrap_or("").to_string();
        req = req.header(name, value);
    }
    let res = req.send().await.map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("拉取失败（{}）", res.status()));
    }
    let j: serde_json::Value = res.json().await.map_err(|e| e.to_string())?;
    let list = j.get("data").or_else(|| j.get("models")).and_then(|v| v.as_array());
    Ok(list
        .map(|arr| {
            arr.iter()
                .filter_map(|m| m.get("id").or_else(|| m.get("name")))
                .filter_map(|v| v.as_str())
                .map(|s| s.to_string())
                .collect()
        })
        .unwrap_or_default())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            fs::create_dir_all(&dir).ok();
            app.manage(Store { dir });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            read_data,
            write_data,
            backup_data,
            ai_chat,
            fetch_models
        ])
        .run(tauri::generate_context!())
        .expect("身体志启动失败");
}
