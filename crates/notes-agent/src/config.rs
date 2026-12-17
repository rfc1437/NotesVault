//! The endpoint the agent talks to, as the user configured it: plain values, kept with the
//! settings. Nothing here reaches the network.
use serde::{Deserialize, Serialize};

/// The context size where the user gave none (`Endpoint::context_size`): cautious, since a
/// local server is often started with less than its model could hold.
pub const DEFAULT_CONTEXT: u32 = 32_000;

/// Which wire format the endpoint speaks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// OpenAI's chat completions (`POST <base URL>/chat/completions`): what OpenAI, Ollama,
    /// llama.cpp, LM Studio, OpenRouter and most gateways answer.
    #[default]
    OpenAi,
    /// Anthropic's messages (`POST <base URL>/v1/messages`).
    Anthropic,
}

/// How much the model is asked to reason before it answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    /// Nothing is said about it: the request is as it would be without this setting, so
    /// that a server which refuses a parameter it does not know keeps working.
    #[default]
    Default,
    Low,
    Medium,
    High,
    /// more than `High`, where the endpoint has such a level (some name their highest so,
    /// and know no `high`)
    XHigh,
}

impl Effort {
    /// All of them, in the order a choice shows them.
    pub const ALL: [Effort; 5] = [
        Effort::Default,
        Effort::Low,
        Effort::Medium,
        Effort::High,
        Effort::XHigh,
    ];
}

/// An endpoint and what is asked of it. The API key is no part of it: that is kept by the
/// system's password store (`crate::key`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Endpoint {
    pub kind: Kind,
    /// where it is: `https://api.openai.com/v1`, `http://localhost:11434/v1`,
    /// `https://api.anthropic.com`. Empty: there is no agent.
    pub base_url: String,
    /// the model asked, by the name the endpoint knows it by
    pub model: String,
    /// how many tokens the model's context holds; none: `DEFAULT_CONTEXT`. Our own bound,
    /// for when to compact and for what is shown as used. Never sent.
    pub context_size: Option<u32>,
    pub effort: Effort,
    /// how many tokens a conversation may fill before its older turns are summarised ahead
    /// of the next message; none: `COMPACT_AT` hundredths of the context
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compact_at: Option<u32>,
    /// the model reads pictures: `web_fetch` offers it a picture of the page
    /// (`screenshot`), which goes to the endpoint with the text. Off where not set.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub vision: bool,
}

/// How full the model's context may be, in hundredths, before the older turns of a session
/// are summarised ahead of the next message, where the user set no number of tokens.
pub const COMPACT_AT: u64 = 80;

impl Endpoint {
    /// There is an endpoint to talk to.
    pub fn configured(&self) -> bool {
        !self.base_url.trim().is_empty()
    }

    /// How many tokens the context holds, as far as we go by it.
    pub fn context(&self) -> u32 {
        self.context_size
            .filter(|n| *n > 0)
            .unwrap_or(DEFAULT_CONTEXT)
    }

    /// How many tokens a conversation may fill before its older turns are summarised.
    pub fn compact_at(&self) -> u64 {
        self.compact_at
            .filter(|n| *n > 0)
            .map_or(u64::from(self.context()) * COMPACT_AT / 100, u64::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An endpoint is read from what an older version wrote (keys missing), and written
    /// with the names the settings file shows.
    #[test]
    fn endpoint_is_kept_as_plain_json() {
        let e: Endpoint =
            serde_json::from_str(r#"{"base_url":"http://localhost:11434/v1"}"#).unwrap();
        assert_eq!(
            e,
            Endpoint {
                base_url: "http://localhost:11434/v1".into(),
                ..Endpoint::default()
            }
        );
        assert!(e.configured() && e.context() == DEFAULT_CONTEXT);
        let e = Endpoint {
            kind: Kind::Anthropic,
            base_url: "https://api.anthropic.com".into(),
            model: "m".into(),
            context_size: Some(200_000),
            effort: Effort::High,
            compact_at: None,
            vision: false,
        };
        let text = serde_json::to_string(&e).unwrap();
        assert_eq!(
            text,
            r#"{"kind":"anthropic","base_url":"https://api.anthropic.com","model":"m","context_size":200000,"effort":"high"}"#
        );
        assert_eq!(serde_json::from_str::<Endpoint>(&text).unwrap(), e);
        assert_eq!(e.context(), 200_000);
        // (that the model reads pictures is written where it does)
        let seeing = Endpoint {
            vision: true,
            ..e.clone()
        };
        let text = serde_json::to_string(&seeing).unwrap();
        assert!(
            text.ends_with(r#","effort":"high","vision":true}"#),
            "{text}"
        );
        assert_eq!(serde_json::from_str::<Endpoint>(&text).unwrap(), seeing);
        assert!(
            !Endpoint {
                base_url: "  ".into(),
                ..Endpoint::default()
            }
            .configured()
        );
        assert_eq!(
            Endpoint {
                context_size: Some(0),
                ..Endpoint::default()
            }
            .context(),
            DEFAULT_CONTEXT
        );
        // summarised at four fifths of the context, or at the number of tokens that is set
        assert_eq!(
            (e.compact_at(), Endpoint::default().compact_at()),
            (160_000, 25_600)
        );
        let set = Endpoint {
            compact_at: Some(50_000),
            ..e
        };
        assert_eq!(set.compact_at(), 50_000);
        assert!(
            serde_json::to_string(&set)
                .unwrap()
                .ends_with(r#""effort":"high","compact_at":50000}"#)
        );
    }
}
