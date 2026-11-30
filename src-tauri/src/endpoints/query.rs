//! „Modelle abfragen“ (ADR 083): fragt den Server je Art, ohne zu speichern. Der Wert der
//! Schlüsselvariable wird hier im Prozess gelesen und geht nur in den `Authorization`-Kopf; er steht in
//! keinem Satz, keinem Ereignis und keiner Tabelle.
use std::env;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::model::{EndpointKind, ModelQuery, QueriedModel};
use super::validate::normalize_url;
use crate::agent_types::prompt::grouped;

/// Zeitlimit der ganzen Abfrage, nicht je Anfrage.
const TIMEOUT: Duration = Duration::from_secs(5);
/// Darunter warnt die Liste (A9).
pub const WARN_BELOW_TOKENS: u32 = 32_768;
const OLLAMA_UNKNOWN_WINDOW: &str =
    "Kontextfenster unbekannt, Ollama nutzt dann seinen Standard (4k unter 24 GiB).";
const UNKNOWN_WINDOW: &str = "Kontextfenster unbekannt; trage es ein.";
const NO_TOOLS: &str = "Meldet keine Werkzeuge: wird für Sessions nicht angeboten.";

/// Fragt den Server unter `base_url`; die Variable `key_variable` liefert einen Schlüssel, wenn sie
/// gesetzt und nicht leer ist.
pub fn query_models(kind: EndpointKind, base_url: &str, key_variable: Option<&str>) -> ModelQuery {
    let bearer = bearer_from(key_variable, |name| env::var(name).ok());
    query_with(kind, base_url, bearer.as_deref())
}

/// Ohne Name, mit leerer oder nicht gesetzter Variable gibt es keinen Schlüssel und keinen Kopf.
pub fn bearer_from(
    key_variable: Option<&str>,
    lookup: impl Fn(&str) -> Option<String>,
) -> Option<String> {
    let name = key_variable?.trim();
    let value = lookup(name)?;
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

pub fn query_with(kind: EndpointKind, base_url: &str, bearer: Option<&str>) -> ModelQuery {
    let base_url = match normalize_url(base_url) {
        Ok(url) => url,
        Err(error) => return failed(error.to_string()),
    };
    let client = Client {
        base_url: &base_url,
        bearer,
        started: Instant::now(),
    };
    let result = match kind {
        EndpointKind::Vllm => vllm(&client),
        EndpointKind::Ollama => ollama(&client),
        EndpointKind::LmStudio => lm_studio(&client),
        EndpointKind::Other => other(&client),
    };
    match result {
        Ok(models) => ModelQuery {
            models,
            error: None,
        },
        Err(sentence) => failed(sentence),
    }
}

/// Die Kennungen aus `/v1/models` (vor jedem Start einer Endpunkt-Session, V8); ein Fehler ist ein Satz
/// mit Adresse und Statuscode wie bei „Modelle abfragen“.
pub fn offered_models(base_url: &str, bearer: Option<&str>) -> Result<Vec<String>, String> {
    let client = Client {
        base_url,
        bearer,
        started: Instant::now(),
    };
    let body = client.call("/v1/models", None)?;
    Ok(entries(&client, "/v1/models", &body)?
        .iter()
        .filter_map(id_of)
        .collect())
}

fn failed(sentence: String) -> ModelQuery {
    ModelQuery {
        models: Vec::new(),
        error: Some(sentence),
    }
}

struct Client<'a> {
    base_url: &'a str,
    bearer: Option<&'a str>,
    started: Instant,
}

fn timed_out(url: &str) -> String {
    format!("{url} nicht erreichbar: Zeitlimit von 5 s überschritten")
}

impl Client<'_> {
    fn is_expired(&self) -> bool {
        self.started.elapsed() >= TIMEOUT
    }

    /// Ein Satz mit der Adresse (und dem Statuscode) bei jedem Fehler.
    fn call(&self, path: &str, body: Option<Value>) -> Result<Value, String> {
        let url = format!("{}{path}", self.base_url);
        let remaining = TIMEOUT
            .checked_sub(self.started.elapsed())
            .filter(|left| !left.is_zero())
            .ok_or_else(|| timed_out(&url))?;
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(remaining))
            // Sonst wäre ein Status ab 400 ein Fehler ohne Statuscode.
            .http_status_as_error(false)
            .build()
            .into();
        let sent = match body {
            None => {
                let mut request = agent.get(&url);
                if let Some(key) = self.bearer {
                    request = request.header("Authorization", &format!("Bearer {key}"));
                }
                request.call()
            }
            Some(body) => {
                let mut request = agent.post(&url).header("Content-Type", "application/json");
                if let Some(key) = self.bearer {
                    request = request.header("Authorization", &format!("Bearer {key}"));
                }
                request.send(body.to_string())
            }
        };
        let mut response =
            sent.map_err(|error: ureq::Error| format!("{url} nicht erreichbar: {error}"))?;
        let status = response.status().as_u16();
        match status {
            200..=299 => {}
            401 | 403 if self.bearer.is_some() => {
                return Err(format!("{url} lehnt den Schlüssel ab ({status})"));
            }
            401 | 403 => {
                return Err(format!(
                    "{url} verlangt einen Schlüssel ({status}); trage die Variable ein, die ihn enthält"
                ));
            }
            _ => return Err(format!("{url} antwortet mit Status {status}")),
        }
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(|_| format!("{url} Antwort unlesbar"))?;
        serde_json::from_str(&text).map_err(|_| format!("{url} Antwort unlesbar"))
    }
}

/// `data[]` einer Antwort im Stil von `/v1/models`.
fn entries<'a>(client: &Client<'_>, path: &str, body: &'a Value) -> Result<&'a Vec<Value>, String> {
    body.get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{}{path} Antwort unlesbar", client.base_url))
}

fn id_of(entry: &Value) -> Option<String> {
    entry.get("id").and_then(Value::as_str).map(str::to_owned)
}

fn number(value: Option<&Value>) -> Option<u32> {
    value
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| *n > 0)
}

/// Die Warnung zu Fenster und Werkzeugen; `unknown` ist der Satz, wenn das Fenster fehlt.
fn warning(window: Option<u32>, has_tools: Option<bool>, unknown: &str) -> Option<String> {
    let mut sentences: Vec<String> = Vec::new();
    match window {
        None => sentences.push(unknown.to_owned()),
        Some(window) if window < WARN_BELOW_TOKENS => sentences.push(format!(
            "Kontextfenster {} unter {}: der Systemprompt des eigenen Agenten samt Werkzeugen braucht davon rund {} Tokens.",
            grouped(window as usize),
            grouped(WARN_BELOW_TOKENS as usize),
            grouped(super::AGENT_OVERHEAD_TOKENS as usize)
        )),
        Some(_) => {}
    }
    if has_tools == Some(false) {
        sentences.push(NO_TOOLS.to_owned());
    }
    (!sentences.is_empty()).then(|| sentences.join(" "))
}

fn queried(
    id: String,
    window: Option<u32>,
    has_vision: Option<bool>,
    has_tools: Option<bool>,
    unknown_window: &str,
) -> QueriedModel {
    QueriedModel {
        warning: warning(window, has_tools, unknown_window),
        id,
        context_window: window,
        has_vision,
        has_tools,
    }
}

/// vLLM: `max_model_len` je Modell in `/v1/models`.
fn vllm(client: &Client<'_>) -> Result<Vec<QueriedModel>, String> {
    let body = client.call("/v1/models", None)?;
    Ok(entries(client, "/v1/models", &body)?
        .iter()
        .filter_map(|entry| {
            let window = number(entry.get("max_model_len"));
            Some(queried(id_of(entry)?, window, None, None, UNKNOWN_WINDOW))
        })
        .collect())
}

/// Anderer Server: nur die Kennungen; alles andere trägt der Nutzer ein.
fn other(client: &Client<'_>) -> Result<Vec<QueriedModel>, String> {
    let body = client.call("/v1/models", None)?;
    Ok(entries(client, "/v1/models", &body)?
        .iter()
        .filter_map(|entry| Some(queried(id_of(entry)?, None, None, None, UNKNOWN_WINDOW)))
        .collect())
}

/// LM Studio: `/api/v0/models` kennt Art, Zustand und Fenster; Einbettungsmodelle fallen weg.
fn lm_studio(client: &Client<'_>) -> Result<Vec<QueriedModel>, String> {
    let body = client.call("/api/v0/models", None)?;
    let mut models: Vec<(bool, QueriedModel)> = entries(client, "/api/v0/models", &body)?
        .iter()
        .filter_map(|entry| {
            let has_vision = match entry.get("type").and_then(Value::as_str)? {
                "llm" => false,
                "vlm" => true,
                _ => return None,
            };
            let window = number(entry.get("loaded_context_length"))
                .or_else(|| number(entry.get("max_context_length")));
            let loaded = entry.get("state").and_then(Value::as_str) == Some("loaded");
            Some((
                loaded,
                queried(
                    id_of(entry)?,
                    window,
                    Some(has_vision),
                    None,
                    UNKNOWN_WINDOW,
                ),
            ))
        })
        .collect();
    // Geladene zuerst, wie in der Liste der Einstellungen bisher.
    models.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| left.1.id.cmp(&right.1.id))
    });
    Ok(models.into_iter().map(|(_, model)| model).collect())
}

/// Ollama: Kennungen aus `/v1/models`, geladenes Fenster aus `/api/ps`, sonst `num_ctx` und die
/// Fähigkeiten aus `/api/show`. Scheitert nur eine Auskunft über ein Modell, bleibt es ohne Angabe; ist
/// dabei die Frist um, endet die Abfrage mit dem Satz zum Zeitlimit.
fn ollama(client: &Client<'_>) -> Result<Vec<QueriedModel>, String> {
    let body = client.call("/v1/models", None)?;
    let ids: Vec<String> = entries(client, "/v1/models", &body)?
        .iter()
        .filter_map(id_of)
        .collect();
    // Ältere Ollama-Versionen kennen `/api/ps` nicht: dann gilt kein Modell als geladen.
    let loaded: Vec<(String, u32)> = client
        .call("/api/ps", None)
        .ok()
        .and_then(|ps| {
            ps.get("models").and_then(Value::as_array).map(|models| {
                models
                    .iter()
                    .filter_map(|model| {
                        let name = model
                            .get("model")
                            .or_else(|| model.get("name"))
                            .and_then(Value::as_str)?;
                        Some((name.to_owned(), number(model.get("context_length"))?))
                    })
                    .collect()
            })
        })
        .unwrap_or_default();
    let mut models = Vec::new();
    for id in ids {
        let shown = match client.call("/api/show", Some(json!({ "model": id }))) {
            Ok(shown) => Some(shown),
            // Die Frist der ganzen Abfrage ist um: ein Fehler wie jede Zeitüberschreitung, keine
            // fehlende Auskunft über ein Modell.
            Err(_) if client.is_expired() => {
                return Err(timed_out(&format!("{}/api/show", client.base_url)));
            }
            Err(_) => None,
        };
        let capabilities: Option<Vec<&str>> = shown
            .as_ref()
            .and_then(|shown| shown.get("capabilities"))
            .and_then(Value::as_array)
            .map(|list| list.iter().filter_map(Value::as_str).collect());
        // Ein Einbettungsmodell antwortet nicht im Chat.
        if capabilities
            .as_ref()
            .is_some_and(|list| !list.contains(&"completion"))
        {
            continue;
        }
        let window = loaded
            .iter()
            .find(|(name, _)| *name == id)
            .map(|(_, window)| *window)
            .or_else(|| {
                shown
                    .as_ref()
                    .and_then(|shown| shown.get("parameters"))
                    .and_then(Value::as_str)
                    .and_then(num_ctx)
            });
        let has_vision = capabilities.as_ref().map(|list| list.contains(&"vision"));
        let has_tools = capabilities.as_ref().map(|list| list.contains(&"tools"));
        models.push(queried(
            id,
            window,
            has_vision,
            has_tools,
            OLLAMA_UNKNOWN_WINDOW,
        ));
    }
    Ok(models)
}

/// `num_ctx 8192` aus dem Text `parameters` von `/api/show` (eine Zeile je Parameter).
fn num_ctx(parameters: &str) -> Option<u32> {
    parameters.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        (words.next()? == "num_ctx")
            .then(|| words.next()?.parse::<u32>().ok())
            .flatten()
            .filter(|n| *n > 0)
    })
}
