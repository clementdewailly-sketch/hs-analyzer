//! Bob, l'assistant conversationnel : un modèle de langage local servi par Ollama
//! (https://ollama.com), interrogé avec le résumé de la partie en cours.
//! Les réponses arrivent mot à mot à l'interface (événement « bob »).

use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use hs_core::ai::context::{game_context, BOB_PERSONA};
use hs_core::engine::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};

use crate::settings::Settings;

const OLLAMA: &str = "http://127.0.0.1:11434";
pub const DEFAULT_MODEL: &str = "qwen3:8b";

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Serialize)]
pub struct BobStatus {
    /// Ollama répond sur ce PC
    pub running: bool,
    pub models: Vec<String>,
    pub model: String,
    /// Le modèle choisi est installé
    pub ready: bool,
    pub comments: bool,
}

#[derive(Clone, Deserialize)]
pub struct Msg {
    pub role: String,
    pub content: String,
}

fn installed_models() -> Option<Vec<String>> {
    let v: Value = ureq::get(&format!("{OLLAMA}/api/tags")).timeout(Duration::from_millis(1500)).call().ok()?.into_json().ok()?;
    Some(v["models"].as_array()?.iter().filter_map(|m| m["name"].as_str().map(str::to_string)).collect())
}

pub fn status(settings: &RwLock<Settings>) -> BobStatus {
    let s = settings.read().unwrap_or_else(|e| e.into_inner());
    let model = s.bob_model.clone().unwrap_or_else(|| DEFAULT_MODEL.into());
    let models = installed_models();
    // « qwen3:8b » est installé sous ce nom, « mistral » sous « mistral:latest »
    let ready = models.as_ref().is_some_and(|m| m.iter().any(|x| x == &model || x == &format!("{model}:latest")));
    BobStatus { running: models.is_some(), models: models.unwrap_or_default(), model, ready, comments: s.bob_comments }
}

/// Pose une question à Bob ; la réponse est diffusée par l'événement « bob ». Renvoie l'id.
pub fn ask(app: AppHandle, engine: Arc<Mutex<Engine>>, settings: Arc<RwLock<Settings>>, question: String, history: Vec<Msg>) -> u64 {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    std::thread::spawn(move || {
        let context = game_context(&engine.lock().unwrap_or_else(|e| e.into_inner()).payload());
        let model = settings.read().unwrap_or_else(|e| e.into_inner()).bob_model.clone().unwrap_or_else(|| DEFAULT_MODEL.into());
        let mut messages = vec![json!({ "role": "system", "content": format!("{BOB_PERSONA}\n\nFaits de la partie en cours :\n{context}") })];
        for m in history.iter().rev().take(8).rev().filter(|m| m.role == "user" || m.role == "assistant") {
            messages.push(json!({ "role": m.role, "content": m.content }));
        }
        messages.push(json!({ "role": "user", "content": question }));
        let model = model.clone();
        chat_stream(OLLAMA, &model, messages, |delta, done, error| {
            let _ = app.emit("bob", json!({ "id": id, "delta": delta, "done": done, "error": error }));
        });
    });
    id
}

/// Envoie la conversation à Ollama et rend la réponse morceau par morceau :
/// `emit(texte, fini, erreur)`. Le dernier appel a toujours `fini = true`.
pub fn chat_stream(base: &str, model: &str, messages: Vec<Value>, mut emit: impl FnMut(&str, bool, Option<String>)) {
    let body = |think: bool| {
        let mut b = json!({ "model": model, "messages": messages, "stream": true, "options": { "temperature": 0.6, "num_ctx": 8192 } });
        if !think {
            b["think"] = json!(false); // pas de raisonnement affiché : réponse plus rapide
        }
        b
    };
    let call = |b: Value| ureq::post(&format!("{base}/api/chat")).timeout(Duration::from_secs(180)).send_json(b);
    // Certains modèles refusent le paramètre « think » : on réessaie sans.
    let resp = match call(body(false)) {
        Err(ureq::Error::Status(400, _)) => call(body(true)),
        r => r,
    };
    match resp {
        Ok(r) => {
            for line in BufReader::new(r.into_reader()).lines().map_while(Result::ok) {
                let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                if let Some(err) = v["error"].as_str() {
                    emit("", true, Some(err.to_string()));
                    return;
                }
                let done = v["done"].as_bool().unwrap_or(false);
                emit(v["message"]["content"].as_str().unwrap_or(""), done, None);
                if done {
                    return;
                }
            }
            emit("", true, None);
        }
        Err(ureq::Error::Status(code, r)) => {
            let msg = r.into_string().unwrap_or_default();
            emit("", true, Some(format!("Ollama a refusé la demande ({code}) : {msg}")));
        }
        Err(e) => {
            log::warn!("Bob : requête à Ollama impossible : {e}");
            emit("", true, Some("Ollama ne répond pas sur ce PC. Est-il installé et lancé ?".into()));
        }
    }
}

/// Télécharge un modèle dans Ollama ; la progression est diffusée par « bob-pull ».
pub fn pull(app: AppHandle, model: String) {
    std::thread::spawn(move || {
        let send = |v: Value| {
            let _ = app.emit("bob-pull", v);
        };
        match ureq::post(&format!("{OLLAMA}/api/pull")).timeout(Duration::from_secs(3 * 3600)).send_json(json!({ "model": model, "stream": true })) {
            Ok(r) => {
                for line in BufReader::new(r.into_reader()).lines().map_while(Result::ok) {
                    let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                    let done = v["status"] == "success";
                    send(json!({ "status": v["status"], "completed": v["completed"], "total": v["total"], "error": v["error"], "done": done }));
                    if done || v["error"].is_string() {
                        return;
                    }
                }
            }
            Err(e) => send(json!({ "error": format!("Ollama ne répond pas ({e})"), "done": true })),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// Faux Ollama : refuse « think » (400) puis répond en flux NDJSON.
    fn fake_ollama() -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in l.incoming().take(2) {
                let mut s = stream.unwrap();
                let mut buf = vec![0u8; 65536];
                let n = s.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                if req.contains("\"think\":false") {
                    let body = r#"{"error":"does not support thinking"}"#;
                    write!(s, "HTTP/1.1 400 Bad Request\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
                } else {
                    let body = "{\"message\":{\"content\":\"Salut \"},\"done\":false}\n{\"message\":{\"content\":\"l'ami !\"},\"done\":false}\n{\"message\":{\"content\":\"\"},\"done\":true}\n";
                    write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
                }
            }
        });
        addr
    }

    #[test]
    fn streams_and_retries_without_think() {
        let base = fake_ollama();
        let mut text = String::new();
        let mut finished = 0;
        chat_stream(&base, "qwen3:8b", vec![json!({"role":"user","content":"?"})], |d, done, err| {
            assert!(err.is_none(), "{err:?}");
            text.push_str(d);
            finished += done as u32;
        });
        assert_eq!(text, "Salut l'ami !");
        assert_eq!(finished, 1);
    }

    #[test]
    fn reports_when_ollama_is_missing() {
        let mut err = None;
        chat_stream("http://127.0.0.1:1", "qwen3:8b", vec![], |_, done, e| {
            assert!(done);
            err = e;
        });
        assert!(err.unwrap().contains("Ollama"));
    }
}
