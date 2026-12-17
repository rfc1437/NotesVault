//! The endpoint opencode is set up with on this machine, read from its settings: what
//! **Import from opencode** in the agent's settings takes over, so that a model that is set
//! up there need not be typed in again here.
//!
//! Read: opencode's own settings (`opencode.jsonc` or `opencode.json` in its folder under
//! `~/.config`), of them the model it asks by default (`model`, as `provider/model`) and
//! that provider's address and key (`provider.<name>.options`), and, where the key is not
//! there, the key opencode keeps for the provider (`auth.json` in its data folder). Nothing
//! is written there, and nothing is taken that is not named here.
use crate::config::{Effort, Endpoint, Kind};
use serde_json::Value;
use std::path::PathBuf;

/// What was found in opencode's settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Imported {
    pub endpoint: Endpoint,
    /// the key of the provider; empty where it has none
    pub key: String,
    /// the provider as opencode names it: for the user to see what was taken
    pub provider: String,
    /// what opencode calls the model, where it gives it a name of its own
    pub name: String,
    /// it is the model opencode asks by default
    pub default: bool,
}

impl Imported {
    /// The line a list to choose from shows of it: its provider, its model, and what there
    /// is more to say (its name, the size of its context, that it is opencode's default).
    pub fn label(&self) -> String {
        let mut more = vec![];
        if !self.name.is_empty() && self.name != self.endpoint.model {
            more.push(self.name.clone());
        }
        if let Some(context) = self.endpoint.context_size {
            more.push(format!("{}k", context / 1000));
        }
        if self.default {
            more.push(notes_core::i18n::tr("opencode's default").to_string());
        }
        let more = if more.is_empty() {
            String::new()
        } else {
            format!("  ({})", more.join(", "))
        };
        format!("{} · {}{more}", self.provider, self.endpoint.model)
    }
}

/// The text of a JSONC file as JSON: without its comments, and without the commas that
/// stand before a closing bracket.
fn jsonc(text: &str) -> String {
    let (mut out, mut chars, mut in_string) = (String::new(), text.chars().peekable(), false);
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            match c {
                '\\' => out.extend(chars.next()),
                '"' => in_string = false,
                _ => {}
            }
        } else if c == '"' {
            in_string = true;
            out.push(c);
        } else if c == '/' && chars.peek() == Some(&'/') {
            for d in chars.by_ref() {
                if d == '\n' {
                    out.push('\n');
                    break;
                }
            }
        } else if c == '/' && chars.peek() == Some(&'*') {
            let mut last = ' ';
            for d in chars.by_ref().skip(1) {
                if last == '*' && d == '/' {
                    break;
                }
                last = d;
            }
        } else {
            out.push(c);
        }
    }
    // (a comma with nothing but blanks between it and a closing bracket; none inside a text)
    let (mut json, mut in_string, mut escaped) = (String::new(), false, false);
    for (i, c) in out.char_indices() {
        if in_string {
            (in_string, escaped) = (escaped || c != '"', !escaped && c == '\\');
        } else if c == '"' {
            in_string = true;
        } else if c == ',' && out[i + 1..].trim_start().starts_with(['}', ']']) {
            continue;
        }
        json.push(c);
    }
    json
}

/// The file of opencode's settings: the one `NOTES_VAULT_LIVE_CONFIG` names (a test's),
/// else the one in its folder under the home folder.
fn settings_file() -> Option<PathBuf> {
    if let Some(named) = std::env::var_os("NOTES_VAULT_LIVE_CONFIG") {
        return Some(PathBuf::from(named));
    }
    let dir = std::env::home_dir()?.join(".config").join("opencode");
    ["opencode.jsonc", "opencode.json"]
        .into_iter()
        .map(|name| dir.join(name))
        .find(|p| p.is_file())
}

/// The file opencode keeps the keys of its providers in.
fn auth_file() -> Option<PathBuf> {
    Some(
        std::env::home_dir()?
            .join(".local")
            .join("share")
            .join("opencode")
            .join("auth.json"),
    )
}

/// What a value of opencode's settings says, where it names a variable of the environment
/// (`{env:NAME}`) in place of the text itself.
fn resolved(text: &str) -> String {
    match text.strip_prefix("{env:").and_then(|t| t.strip_suffix('}')) {
        Some(name) => std::env::var(name).unwrap_or_default(),
        None => text.to_string(),
    }
}

/// The settings `text` (opencode's, as JSONC), read.
fn settings(text: &str) -> Result<Value, String> {
    serde_json::from_str(&jsonc(text)).map_err(|e| {
        format!(
            "{} ({e})",
            notes_core::i18n::tr("opencode's settings could not be read.")
        )
    })
}

/// The model `model` of the provider `provider` of opencode's settings `config`, as an
/// endpoint of ours, with the key `auth` (the text of opencode's `auth.json`, if there is
/// one) keeps for the provider where the settings hold none. None where the provider has no
/// address: it is one opencode knows by itself.
fn taken(config: &Value, auth: Option<&str>, provider: &str, model: &str) -> Option<Imported> {
    let entry = &config["provider"][provider];
    let options = &entry["options"];
    let base_url = options["baseURL"]
        .as_str()
        .map(resolved)
        .filter(|u| !u.trim().is_empty())?;
    let mut key = options["apiKey"].as_str().map(resolved).unwrap_or_default();
    if key.is_empty()
        && let Some(kept) = auth.and_then(|a| serde_json::from_str::<Value>(a).ok())
        && kept[provider]["type"] == "api"
    {
        key = kept[provider]["key"]
            .as_str()
            .unwrap_or_default()
            .to_string();
    }
    let kind = if entry["npm"]
        .as_str()
        .is_some_and(|npm| npm.contains("anthropic"))
    {
        Kind::Anthropic
    } else {
        Kind::OpenAi
    };
    let set_up = &entry["models"][model];
    let context_size = set_up["limit"]["context"]
        .as_u64()
        .and_then(|n| u32::try_from(n).ok());
    // (`model` of the settings is "provider/model", and a model's own name may hold more slashes)
    let default =
        config["model"].as_str().and_then(|m| m.split_once('/')) == Some((provider, model));
    Some(Imported {
        endpoint: Endpoint {
            kind,
            base_url,
            model: model.to_string(),
            context_size,
            effort: Effort::Default,
            compact_at: None,
            // (what the settings say the model takes in: pictures among it)
            vision: set_up["modalities"]["input"]
                .as_array()
                .is_some_and(|input| input.iter().any(|i| i == "image")),
        },
        key,
        provider: provider.to_string(),
        name: set_up["name"].as_str().unwrap_or_default().to_string(),
        default,
    })
}

/// Every model the settings `text` set up at a provider with an address: what the user
/// chooses one of to take over. The one opencode asks by default comes first, the others by
/// provider and model. Why there is none, where there is none.
fn parse_all(text: &str, auth: Option<&str>) -> Result<Vec<Imported>, String> {
    let config = settings(text)?;
    let mut found = vec![];
    for (provider, entry) in config["provider"].as_object().into_iter().flatten() {
        for model in entry["models"]
            .as_object()
            .into_iter()
            .flat_map(|models| models.keys())
        {
            found.extend(taken(&config, auth, provider, model));
        }
    }
    // (the default, also where its provider lists no models of its own)
    if let Some((provider, model)) = config["model"].as_str().and_then(|m| m.split_once('/'))
        && !found.iter().any(|f| f.default)
    {
        found.extend(taken(&config, auth, provider, model));
    }
    found.sort_by(|a, b| {
        b.default
            .cmp(&a.default)
            .then_with(|| (&a.provider, &a.endpoint.model).cmp(&(&b.provider, &b.endpoint.model)))
    });
    if found.is_empty() {
        return Err(notes_core::i18n::tr("opencode's settings set up no model at a provider with an address of its own (“baseURL”): there is none to take over.").to_string());
    }
    Ok(found)
}

/// Every model opencode is set up with on this machine (`parse_all`, of its files).
pub fn read_all() -> Result<Vec<Imported>, String> {
    let tr = notes_core::i18n::tr;
    let file = settings_file()
        .ok_or_else(|| tr("No settings of opencode were found on this machine.").to_string())?;
    let text = std::fs::read_to_string(&file)
        .map_err(|e| format!("{} ({e})", tr("opencode's settings could not be read.")))?;
    parse_all(
        &text,
        auth_file()
            .and_then(|a| std::fs::read_to_string(a).ok())
            .as_deref(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETTINGS: &str = r#"{
  // the models of the house
  "$schema": "https://opencode.ai/config.json",
  "provider": {
    "local": {
      "npm": "@ai-sdk/openai-compatible",
      "options": { "baseURL": "http://example.invalid:4000/v1", "apiKey": "sk-local", /* more */ },
      "models": { "big/model-a": { "limit": { "context": 262144, "output": 32768 }, "modalities": { "input": ["text", "image"], "output": ["text"] }, }, },
    },
    "claude": { "npm": "@ai-sdk/anthropic", "options": { "baseURL": "https://example.invalid" } },
    "keyed": { "options": { "baseURL": "http://example.invalid/v1", "apiKey": "{env:NV_TEST_NO_SUCH_KEY}" } },
  },
  "model": "local/big/model-a",
}"#;

    /// JSONC is read as JSON: comments and trailing commas go, what stands in a text stays.
    #[test]
    fn jsonc_is_read_as_json() {
        assert_eq!(
            jsonc("{\n  // a comment\n  \"a\": \"x // y, }\", /* b */ \"c\": [1, 2,],\n}"),
            "{\n  \n  \"a\": \"x // y, }\",  \"c\": [1, 2]\n}"
        );
        assert!(serde_json::from_str::<Value>(&jsonc(SETTINGS)).is_ok());
    }

    /// The default model of opencode's settings is taken with its provider's address and
    /// key, its kind and the size of its context; a key the settings do not hold is the one
    /// opencode keeps for the provider.
    #[test]
    fn the_default_model_of_opencode_is_taken_over() {
        let parse = |text: &str, auth: Option<&str>| {
            parse_all(text, auth)
                .unwrap()
                .into_iter()
                .find(|f| f.default)
                .unwrap()
        };
        let found = parse(SETTINGS, None);
        assert_eq!(
            found,
            Imported {
                endpoint: Endpoint {
                    kind: Kind::OpenAi,
                    base_url: "http://example.invalid:4000/v1".into(),
                    model: "big/model-a".into(),
                    context_size: Some(262144),
                    effort: Effort::Default,
                    compact_at: None,
                    // (its settings say it takes pictures)
                    vision: true,
                },
                key: "sk-local".into(),
                provider: "local".into(),
                name: String::new(),
                default: true
            }
        );

        let claude = parse(
            &SETTINGS.replace("local/big/model-a", "claude/opus"),
            Some(
                r#"{"claude": {"type": "api", "key": "sk-kept"}, "openai": {"type": "oauth", "access": "x"}}"#,
            ),
        );
        assert_eq!(
            (
                claude.endpoint.kind,
                claude.endpoint.model.as_str(),
                claude.endpoint.context_size,
                claude.key.as_str(),
                claude.endpoint.vision
            ),
            (Kind::Anthropic, "opus", None, "sk-kept", false)
        );
        // (a key named by a variable that is not set is none; a login that is no key is none either)
        assert_eq!(
            parse(
                &SETTINGS.replace("local/big/model-a", "keyed/m"),
                Some(r#"{"keyed": {"type": "oauth", "access": "x"}}"#)
            )
            .key,
            ""
        );
    }

    /// Every model set up at a provider with an address is offered, the default first, each
    /// with its provider's key; a provider without an address has none to offer.
    #[test]
    fn the_models_of_opencode_are_offered_to_choose_from() {
        let text = r#"{
  "provider": {
    "b": { "options": { "baseURL": "http://b.invalid/v1", "apiKey": "sk-b" }, "models": { "two": { "name": "Model Two", "limit": { "context": 8000 } }, "one": {} } },
    "a": { "npm": "@ai-sdk/anthropic", "options": { "baseURL": "https://a.invalid" }, "models": { "claude": {} } },
    "openai": { "models": { "gpt": {} } },
  },
  "model": "b/two",
}"#;
        let found = parse_all(text, Some(r#"{"a": {"type": "api", "key": "sk-a"}}"#)).unwrap();
        let seen: Vec<(&str, &str, &str, bool)> = found
            .iter()
            .map(|f| {
                (
                    f.provider.as_str(),
                    f.endpoint.model.as_str(),
                    f.key.as_str(),
                    f.default,
                )
            })
            .collect();
        assert_eq!(
            seen,
            [
                ("b", "two", "sk-b", true),
                ("a", "claude", "sk-a", false),
                ("b", "one", "sk-b", false)
            ]
        );
        assert_eq!(
            (found[0].label(), found[1].label()),
            (
                "b · two  (Model Two, 8k, opencode's default)".to_string(),
                "a · claude".to_string()
            )
        );
        assert_eq!(
            (found[1].endpoint.kind, found[1].endpoint.base_url.as_str()),
            (Kind::Anthropic, "https://a.invalid")
        );
        // the default alone, where its provider lists no models; and none at all
        let only = parse_all(r#"{"provider": {"p": {"options": {"baseURL": "http://p.invalid/v1"}}}, "model": "p/m"}"#, None).unwrap();
        assert_eq!(
            (only.len(), only[0].endpoint.model.as_str(), only[0].default),
            (1, "m", true)
        );
        assert!(
            parse_all(
                r#"{"provider": {"openai": {"models": {"gpt": {}}}}, "model": "openai/gpt"}"#,
                None
            )
            .unwrap_err()
            .contains("none to take over")
        );
        assert!(
            parse_all(SETTINGS, None)
                .unwrap()
                .iter()
                .any(|f| f.provider == "local" && f.default)
        );
    }

    /// What cannot be taken over is said: settings that cannot be read, a provider opencode knows by itself.
    #[test]
    fn what_cannot_be_taken_from_opencode_is_said() {
        assert!(
            parse_all("{ not json", None)
                .unwrap_err()
                .contains("could not be read")
        );
        assert!(
            parse_all(r#"{"model": "openai/gpt-x"}"#, None)
                .unwrap_err()
                .contains("none to take over")
        );
    }
}
