//! Der Verwalter-MCP für Codex (ADR 092). `thread/start` und `thread/resume` von `codex app-server`
//! nehmen `config`, eine Tabelle von Überschreibungen wie `-c schlüssel=wert` mit Punkten für
//! verschachtelte Schlüssel; ein HTTP-Server steht unter `mcp_servers.<name>` mit `url` und
//! `bearer_token_env_var`. Die Fundstellen stehen im ADR 092 (ungeprüft gegen eine echte `codex`).
use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

use super::rpc::CallError;
use crate::mcp_access::{SERVER_NAME, TOKEN_VARIABLE};

/// Der Eintrag für den Verwalter, aus der Konfigurationsdatei, die der Verwalter im Argument
/// `--mcp-config` mitgibt (`McpAccess::config_for_codex`). `None`: kein Verwalter-Eintrag mit einem
/// Schlüssel aus der Umgebung, dann startet der Thread ohne MCP. Die `.mcp.json` der Repositories
/// reicht der Übersetzer nicht weiter.
pub fn config_overrides(mcp_configs: &[PathBuf]) -> Option<Value> {
    mcp_configs.iter().find_map(|file: &PathBuf| {
        let text = fs::read_to_string(file).ok()?;
        let config: Value = serde_json::from_str(&text).ok()?;
        let server = config.pointer(&format!("/mcpServers/{SERVER_NAME}"))?;
        let uses_token = server
            .pointer("/headers/Authorization")
            .and_then(Value::as_str)
            .is_some_and(|header: &str| header.contains(&format!("${{{TOKEN_VARIABLE}}}")));
        let url = server.get("url").and_then(Value::as_str)?;
        uses_token.then(|| {
            json!({
                format!("mcp_servers.{SERVER_NAME}.url"): url,
                format!("mcp_servers.{SERVER_NAME}.bearer_token_env_var"): TOKEN_VARIABLE,
            })
        })
    })
}

/// Ein Fehler eines Aufrufs; nur eine Fehlerantwort von Codex lässt `with_fallback` neu versuchen.
/// `String` gilt als Fehlerantwort.
pub trait Refusal {
    fn is_refusal(&self) -> bool;
}

impl Refusal for String {
    fn is_refusal(&self) -> bool {
        true
    }
}

impl Refusal for CallError {
    fn is_refusal(&self) -> bool {
        matches!(self, Self::Refused(_))
    }
}

/// Ruft `call` mit `config`; lehnt Codex den Aufruf mit einer Fehlerantwort ab, einmal ohne den
/// MCP-Eintrag und mit einer Zeile im Log (der Thread läuft dann ohne Verwalter-MCP). Bei
/// Zeitüberschreitung oder beendetem Codex geht der Fehler durch: der erste Aufruf kann noch wirken.
pub fn with_fallback<T, E: Refusal + std::fmt::Display>(
    method: &str,
    mut params: Value,
    overrides: Option<Value>,
    mut call: impl FnMut(Value) -> Result<T, E>,
) -> Result<T, E> {
    let Some(overrides) = overrides else {
        return call(params);
    };
    let without = params.clone();
    params["config"] = overrides;
    match call(params) {
        Ok(result) => Ok(result),
        Err(error) if error.is_refusal() => {
            eprintln!("{method} mit dem Verwalter-MCP abgelehnt ({error}); neuer Versuch ohne MCP");
            call(without)
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    fn config_file(name: &str, authorization: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("verwalter-codex-mcp-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("Ordner");
        let file = dir.join(name);
        let config = json!({
            "mcpServers": { SERVER_NAME: {
                "type": "http",
                "url": "http://127.0.0.1:5000/mcp",
                "headers": { "Authorization": authorization },
            } },
        });
        fs::write(&file, config.to_string()).expect("Datei");
        file
    }

    #[test]
    fn the_thread_config_names_the_url_and_the_variable_of_the_key_and_never_the_key() {
        let file = config_file("with-variable.json", "Bearer ${VERWALTER_MCP_TOKEN}");
        let overrides = config_overrides(&[file]).expect("Eintrag");
        assert_eq!(
            overrides,
            json!({
                "mcp_servers.verwalter.url": "http://127.0.0.1:5000/mcp",
                "mcp_servers.verwalter.bearer_token_env_var": "VERWALTER_MCP_TOKEN",
            })
        );
    }

    #[test]
    fn a_file_with_the_key_inside_gives_codex_no_entry() {
        let file = config_file("with-key.json", "Bearer abc123");
        assert!(config_overrides(&[file]).is_none());
        assert!(config_overrides(&[PathBuf::from("fehlt.json")]).is_none());
    }

    #[test]
    fn the_params_carry_config_with_the_entry_and_a_refusal_starts_the_thread_once_without_it() {
        let seen: RefCell<Vec<Value>> = RefCell::new(Vec::new());
        let overrides = Some(json!({ "mcp_servers.verwalter.url": "u" }));
        let result = with_fallback("thread/start", json!({ "cwd": "x" }), overrides, |params| {
            seen.borrow_mut().push(params.clone());
            if params.get("config").is_some() {
                Err("config abgelehnt".to_owned())
            } else {
                Ok(1)
            }
        });
        assert_eq!(result, Ok(1));
        let seen = seen.into_inner();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0]["config"]["mcp_servers.verwalter.url"], "u");
        assert!(seen[1].get("config").is_none());
    }

    #[test]
    fn a_timeout_or_a_closed_codex_gives_no_second_call() {
        let mut calls = 0;
        let overrides = Some(json!({ "mcp_servers.verwalter.url": "u" }));
        let result = with_fallback("thread/start", json!({}), overrides, |_| {
            calls += 1;
            Err::<(), CallError>(CallError::Other("keine Antwort von Codex".to_owned()))
        });
        assert_eq!(
            result,
            Err(CallError::Other("keine Antwort von Codex".to_owned()))
        );
        assert_eq!(calls, 1);
    }

    #[test]
    fn an_error_response_of_codex_gives_exactly_one_second_call_without_config() {
        let seen: RefCell<Vec<bool>> = RefCell::new(Vec::new());
        let overrides = Some(json!({ "mcp_servers.verwalter.url": "u" }));
        let result = with_fallback("thread/start", json!({}), overrides, |params| {
            seen.borrow_mut().push(params.get("config").is_some());
            Err::<(), CallError>(CallError::Refused("nein".to_owned()))
        });
        assert!(result.is_err());
        assert_eq!(seen.into_inner(), vec![true, false]);
    }

    #[test]
    fn without_an_entry_the_call_goes_out_once_unchanged() {
        let mut calls = 0;
        let result = with_fallback("thread/resume", json!({ "a": 1 }), None, |params| {
            calls += 1;
            assert_eq!(params, json!({ "a": 1 }));
            Err::<(), String>("kaputt".to_owned())
        });
        assert!(result.is_err());
        assert_eq!(calls, 1);
    }
}
