//! Minimal Allure result writer for the router-connect BDD suite.
//! Each scenario is stored separately so failures are retained.
use serde_json::{Value, json};
use std::{fs, path::Path, time::{SystemTime, UNIX_EPOCH}};
use uuid::Uuid;

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64
}

pub struct ResultData<'a> {
    pub feature: &'a str,
    pub scenario: &'a str,
    pub tags: Vec<&'a str>,
    pub status: &'a str,
    pub message: &'a str,
    pub start: u64,
    pub steps: &'a [Value],
    pub transcript: Option<String>,
}

pub fn write(dir: &Path, data: ResultData<'_>) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let id = Uuid::new_v4().to_string();
    let mut attachments = Vec::new();
    if let Some(transcript) = data.transcript {
        let name = format!("{id}-attachment.txt");
        fs::write(dir.join(&name), transcript)?;
        attachments.push(json!({"name":"CLI transcript", "source":name, "type":"text/plain"}));
    }
    let full_name = format!("{} :: {}", data.feature, data.scenario);
    let mut labels = vec![
        json!({"name":"suite","value":"router-connect-rs"}),
        json!({"name":"feature","value":data.feature}),
        json!({"name":"framework","value":"cucumber-rust"}),
        json!({"name":"language","value":"rust"}),
    ];
    labels.extend(data.tags.iter().map(|tag| json!({"name":"tag","value":tag})));
    let result = json!({
        "uuid": id, "historyId": full_name, "fullName": full_name,
        "name": data.scenario, "status": data.status, "stage": "finished",
        "statusDetails": {"message": data.message},
        "start": data.start, "stop": now_ms(), "labels": labels,
        "steps": data.steps, "attachments": attachments,
    });
    let bytes = serde_json::to_vec_pretty(&result).map_err(std::io::Error::other)?;
    fs::write(dir.join(format!("{id}-result.json")), bytes)
}
