//! Ersatz-Server für Tests (ADR 083, Entscheidung 9): ein Server auf `std::net::TcpListener`, der in
//! der Form antwortet, die die Dokumentation von vLLM, Ollama und LM Studio beschreibt, und die Köpfe
//! jeder Anfrage aufzeichnet. Kein echter Server, keine Abhängigkeit. Die Lanes `anbieter`, `grenzen`
//! und `ep-stationen` erweitern ihn um `/v1/chat/completions`, indem sie `start` einen Handler geben,
//! der diesen Pfad zusätzlich beantwortet.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};

use serde_json::{Value, json};

/// Eine aufgezeichnete Anfrage; Kopfnamen kleingeschrieben.
#[derive(Debug, Clone)]
pub struct Recorded {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Recorded {
    pub fn header(&self, name: &str) -> Option<&str> {
        let name = name.to_lowercase();
        self.headers
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.as_str())
    }
}

pub struct Reply {
    pub status: u16,
    pub content_type: &'static str,
    pub body: String,
}

impl Reply {
    pub fn json(body: &Value) -> Reply {
        Reply {
            status: 200,
            content_type: "application/json",
            body: body.to_string(),
        }
    }

    pub fn status(status: u16) -> Reply {
        Reply {
            status,
            content_type: "application/json",
            body: json!({ "error": { "message": "nein" } }).to_string(),
        }
    }
}

pub struct FakeServer {
    /// `http://127.0.0.1:<Port>`
    pub url: String,
    requests: Arc<Mutex<Vec<Recorded>>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl FakeServer {
    /// Lauscht auf einem freien Port von `127.0.0.1`; `handler` antwortet je Anfrage.
    pub fn start(handler: impl Fn(&Recorded) -> Reply + Send + Sync + 'static) -> FakeServer {
        let listener = TcpListener::bind("127.0.0.1:0").expect("freier Port");
        let url = format!("http://{}", listener.local_addr().expect("Adresse"));
        let requests: Arc<Mutex<Vec<Recorded>>> = Arc::default();
        let stop = Arc::new(AtomicBool::new(false));
        let handler = Arc::new(handler);
        let worker = {
            let (requests, stop) = (requests.clone(), stop.clone());
            thread::spawn(move || {
                for stream in listener.incoming() {
                    if stop.load(Ordering::SeqCst) {
                        return;
                    }
                    let Ok(stream) = stream else { continue };
                    let (requests, handler) = (requests.clone(), handler.clone());
                    thread::spawn(move || serve(stream, &requests, &*handler));
                }
            })
        };
        FakeServer {
            url,
            requests,
            stop,
            worker: Some(worker),
        }
    }

    /// Alle Anfragen bisher, in der Reihenfolge ihres Eintreffens.
    pub fn requests(&self) -> Vec<Recorded> {
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Das Feld `model` jeder Anfrage an `/v1/chat/completions`, in der Reihenfolge des Eintreffens.
    pub fn chat_models(&self) -> Vec<String> {
        self.requests()
            .iter()
            .filter(|request: &&Recorded| request.path == CHAT_PATH)
            .filter_map(|request: &Recorded| {
                serde_json::from_str::<Value>(&request.body).ok()?["model"]
                    .as_str()
                    .map(str::to_owned)
            })
            .collect()
    }

    /// Verlangt `Authorization: Bearer <key>`; sonst 401, wie ein vLLM mit `--api-key`.
    pub fn start_with_key(
        key: &str,
        handler: impl Fn(&Recorded) -> Reply + Send + Sync + 'static,
    ) -> FakeServer {
        let expected = format!("Bearer {key}");
        FakeServer::start(move |request| {
            if request.header("authorization") == Some(expected.as_str()) {
                handler(request)
            } else {
                Reply::status(401)
            }
        })
    }
}

impl Drop for FakeServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Weckt `accept`, damit der Thread endet.
        if let Some(address) = self.url.strip_prefix("http://") {
            let _ = TcpStream::connect(address);
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn serve(stream: TcpStream, requests: &Mutex<Vec<Recorded>>, handler: &dyn Fn(&Recorded) -> Reply) {
    let Some(request) = read_request(&stream) else {
        return;
    };
    requests
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(request.clone());
    let reply = handler(&request);
    let head = format!(
        "HTTP/1.1 {} X\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        reply.status,
        reply.content_type,
        reply.body.len()
    );
    let mut stream = stream;
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(reply.body.as_bytes());
    let _ = stream.flush();
    let _ = stream.shutdown(Shutdown::Write);
}

fn read_request(stream: &TcpStream) -> Option<Recorded> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let (method, path) = (parts.next()?.to_owned(), parts.next()?.to_owned());
    let mut headers = Vec::new();
    loop {
        line.clear();
        reader.read_line(&mut line).ok()?;
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':')?;
        headers.push((name.trim().to_lowercase(), value.trim().to_owned()));
    }
    let length: usize = headers
        .iter()
        .find(|(name, _)| name == "content-length")
        .and_then(|(_, value)| value.parse().ok())
        .unwrap_or(0);
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    Some(Recorded {
        method,
        path,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}

/// vLLM: `/v1/models` mit `max_model_len` je Modell.
pub fn vllm(request: &Recorded) -> Reply {
    match request.path.as_str() {
        "/v1/models" => Reply::json(&json!({
            "object": "list",
            "data": [
                { "id": "Qwen/Qwen3-32B", "object": "model", "created": 1_760_000_000, "owned_by": "vllm",
                  "root": "Qwen/Qwen3-32B", "parent": null, "max_model_len": 40_960, "permission": [] },
                { "id": "small/Model-1B", "object": "model", "created": 1_760_000_000, "owned_by": "vllm",
                  "root": "small/Model-1B", "parent": null, "max_model_len": 8_192, "permission": [] }
            ]
        })),
        _ => Reply::status(404),
    }
}

/// Ollama: `/v1/models` ohne `max_model_len`, `/api/ps` für geladene Modelle, `/api/show` mit
/// `capabilities` und `parameters`. `qwen3:8b` ist geladen, `llava:7b` nicht und hat kein `num_ctx`.
pub fn ollama(request: &Recorded) -> Reply {
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/v1/models") => Reply::json(&json!({
            "object": "list",
            "data": [
                { "id": "qwen3:8b", "object": "model", "created": 1_760_000_000, "owned_by": "library" },
                { "id": "llava:7b", "object": "model", "created": 1_760_000_000, "owned_by": "library" },
                { "id": "nomic-embed-text:latest", "object": "model", "created": 1_760_000_000, "owned_by": "library" }
            ]
        })),
        ("GET", "/api/ps") => Reply::json(&json!({
            "models": [{
                "name": "qwen3:8b", "model": "qwen3:8b", "size": 6_000_000_000_u64,
                "digest": "500a1f067a9f", "details": { "family": "qwen3", "parameter_size": "8.2B" },
                "expires_at": "2026-11-30T10:00:00Z", "size_vram": 6_000_000_000_u64,
                "context_length": 32_768
            }]
        })),
        ("POST", "/api/show") => {
            let asked: Value = serde_json::from_str(&request.body).unwrap_or(Value::Null);
            match asked["model"].as_str() {
                Some("qwen3:8b") => Reply::json(&json!({
                    "parameters": "num_ctx 16384\nstop \"<|im_end|>\"",
                    "capabilities": ["completion", "tools"]
                })),
                Some("llava:7b") => Reply::json(&json!({
                    "parameters": "stop \"</s>\"",
                    "capabilities": ["completion", "vision"]
                })),
                Some("nomic-embed-text:latest") => Reply::json(&json!({
                    "parameters": "",
                    "capabilities": ["embedding"]
                })),
                _ => Reply::status(404),
            }
        }
        _ => Reply::status(404),
    }
}

/// LM Studio: `/api/v0/models` mit Art, Zustand und Fenster.
pub fn lm_studio(request: &Recorded) -> Reply {
    match request.path.as_str() {
        "/api/v0/models" => Reply::json(&json!({
            "object": "list",
            "data": [
                { "id": "qwen2-vl-7b-instruct", "object": "model", "type": "vlm", "publisher": "mlx-community",
                  "arch": "qwen2_vl", "compatibility_type": "mlx", "quantization": "4bit",
                  "state": "not-loaded", "max_context_length": 32_768 },
                { "id": "meta-llama-3.1-8b-instruct", "object": "model", "type": "llm", "publisher": "lmstudio-community",
                  "arch": "llama", "compatibility_type": "gguf", "quantization": "Q4_K_M",
                  "state": "loaded", "max_context_length": 131_072, "loaded_context_length": 4_096 },
                { "id": "text-embedding-nomic-embed-text-v1.5", "object": "model", "type": "embeddings",
                  "publisher": "nomic-ai", "arch": "nomic-bert", "compatibility_type": "gguf",
                  "quantization": "Q4_0", "state": "not-loaded", "max_context_length": 2_048 }
            ]
        })),
        _ => Reply::status(404),
    }
}

/// Anderer Server: nur `/v1/models` im Stil von OpenAI.
pub fn other(request: &Recorded) -> Reply {
    match request.path.as_str() {
        "/v1/models" => Reply::json(&json!({
            "object": "list",
            "data": [{ "id": "gpt-local", "object": "model", "created": 1, "owned_by": "me" }]
        })),
        _ => Reply::status(404),
    }
}

const CHAT_PATH: &str = "/v1/chat/completions";

/// `POST /v1/chat/completions` mit `"stream": true` in der Form der OpenAI-Dokumentation („Streaming“,
/// Objekt `chat.completion.chunk`), wie vLLM, Ollama und LM Studio sie sprechen: Server-Sent Events
/// `data: {…}`, Werkzeug-Aufrufe als `delta.tool_calls` mit `index`, Kennung und Name im ersten Stück
/// und den Argumenten in Teilen, `finish_reason` im letzten Stück der Wahl, mit
/// `stream_options.include_usage` ein Stück mit leerer `choices` und `usage`, zuletzt `data: [DONE]`.
/// Mit Werkzeugen in der Anfrage ruft das Modell das erste davon auf, sonst antwortet es „Hallo“; das
/// Modell der Antwort ist das der Anfrage. `None` für jeden anderen Pfad.
pub fn chat_completions(request: &Recorded) -> Option<Reply> {
    if request.method != "POST" || request.path != CHAT_PATH {
        return None;
    }
    let asked: Value = serde_json::from_str(&request.body).unwrap_or(Value::Null);
    let model = asked["model"].as_str().unwrap_or_default().to_owned();
    let chunk = |choices: Value| {
        json!({
            "id": "chatcmpl-1", "object": "chat.completion.chunk", "created": 1_760_000_000,
            "model": model, "choices": choices
        })
    };
    let tool = asked["tools"][0]["function"]["name"].as_str();
    let mut events: Vec<Value> = vec![chunk(json!([{
        "index": 0, "delta": { "role": "assistant", "content": "" }, "logprobs": null, "finish_reason": null
    }]))];
    let finish = match tool {
        Some(name) => {
            events.push(chunk(json!([{ "index": 0, "delta": { "tool_calls": [{
                "index": 0, "id": "call_1", "type": "function",
                "function": { "name": name, "arguments": "" }
            }] }, "logprobs": null, "finish_reason": null }])));
            for part in ["{\"file_path\":", "\"README.md\"}"] {
                events.push(chunk(json!([{ "index": 0, "delta": { "tool_calls": [{
                    "index": 0, "function": { "arguments": part }
                }] }, "logprobs": null, "finish_reason": null }])));
            }
            "tool_calls"
        }
        None => {
            for part in ["Hal", "lo"] {
                events.push(chunk(json!([{
                    "index": 0, "delta": { "content": part }, "logprobs": null, "finish_reason": null
                }])));
            }
            "stop"
        }
    };
    events.push(chunk(json!([{
        "index": 0, "delta": {}, "logprobs": null, "finish_reason": finish
    }])));
    let mut usage = chunk(json!([]));
    usage["usage"] = json!({ "prompt_tokens": 12, "completion_tokens": 5, "total_tokens": 17 });
    events.push(usage);
    let mut body: String = events
        .iter()
        .map(|event: &Value| format!("data: {event}\n\n"))
        .collect();
    body.push_str("data: [DONE]\n\n");
    Some(Reply {
        status: 200,
        content_type: "text/event-stream",
        body,
    })
}
