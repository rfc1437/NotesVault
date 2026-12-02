//! The endpoint, as rig talks to it: the model of a turn, and the list of models it offers.
//! With `turn`, the one place that knows rig's types: what the rest of the crate and the
//! frontends see is the crate's own (`crate::Session`, `ModelInfo`).
use crate::config::{Effort, Endpoint, Kind};
use crate::http::Ureq;
use rig_core::DynModel;
use rig_core::completion::{CompletionRequest, options};
use rig_core::error::ProviderError;
use rig_core::operation::Completion;
use rig_core::providers::{anthropic, openai};

/// An endpoint that speaks OpenAI's chat completions and is not known to be anyone's in
/// particular: OpenAI's own, a local server, a gateway. No key is sent where none is set.
const OPENAI_COMPATIBLE: openai::wire::Dialect = openai::wire::Dialect::gateway("openai-compatible", "", "OPENAI_API_KEY");

/// An endpoint that speaks Anthropic's messages and is not Anthropic's own.
const ANTHROPIC_COMPATIBLE: anthropic::Dialect = anthropic::compatible("anthropic-compatible", "", "ANTHROPIC_API_KEY", None);

/// A model an endpoint offers (`list`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelInfo {
    /// the name it is asked by: what goes into the model field
    pub id: String,
    /// what it is called, where the endpoint says so and it is not the id again
    pub name: Option<String>,
    /// how many tokens its context holds, where the endpoint says so
    pub context: Option<u32>,
}

fn openai(endpoint: &Endpoint, key: &str, http: Ureq) -> openai::OpenAI {
    openai::OpenAIConfig::with_key(&OPENAI_COMPATIBLE, key).with_auth(openai::wire::Auth::OptionalBearer).with_base_url(endpoint.base_url.trim()).connect(http)
}

fn anthropic(endpoint: &Endpoint, key: &str, http: Ureq) -> anthropic::Anthropic {
    let url = endpoint.base_url.trim();
    // (Anthropic's own: its limits by model, its tool schemas; any other: what a gateway takes)
    let dialect = if anthropic_own(url) { &anthropic::ANTHROPIC } else { &ANTHROPIC_COMPATIBLE };
    anthropic::AnthropicConfig::with_key(dialect, key).with_base_url(url).connect(http)
}

/// The model of `endpoint`, asked through `http` with `key`.
pub(crate) fn model(endpoint: &Endpoint, key: &str, http: Ureq) -> DynModel<Completion> {
    let name = endpoint.model.trim();
    match endpoint.kind {
        // (chat completions, the one route every compatible server has: not OpenAI's responses)
        Kind::OpenAi => openai(endpoint, key, http).chat(name).erase(),
        Kind::Anthropic => anthropic(endpoint, key, http).completion(name).erase(),
    }
}

/// `request`, asking for the reasoning effort of `endpoint` in the form of its kind. With
/// `Effort::Default` it is `request`: nothing is said about reasoning.
///
/// rig maps its own reasoning option by the provider and model it knows, and refuses it for
/// an endpoint that is only compatible. So for those the parameter is written as the wire
/// format has it: `reasoning_effort` for chat completions, `output_config.effort` for
/// messages. Anthropic's own endpoint is rig's to map (its models differ in what they take).
/// A server that knows no such parameter answers with an error, which the session shows.
pub(crate) fn with_effort(request: CompletionRequest, endpoint: &Endpoint) -> CompletionRequest {
    let (word, level) = match endpoint.effort {
        Effort::Default => return request,
        Effort::Low => ("low", options::Effort::Low),
        Effort::Medium => ("medium", options::Effort::Medium),
        Effort::High => ("high", options::Effort::High),
    };
    match endpoint.kind {
        Kind::OpenAi => request.additional_params(serde_json::json!({"reasoning_effort": word})),
        Kind::Anthropic if anthropic_own(&endpoint.base_url) => request.reasoning(level),
        Kind::Anthropic => request.additional_params(serde_json::json!({"output_config": {"effort": word}})),
    }
}

/// The address is Anthropic's own API, not another server that speaks its format.
fn anthropic_own(base_url: &str) -> bool {
    base_url.contains("api.anthropic.com")
}

/// The models `endpoint` offers, asked now (`GET <base URL>/models` in the form of its
/// kind), in the order it gives them.
pub(crate) async fn list(endpoint: &Endpoint, key: &str, http: Ureq) -> Result<Vec<ModelInfo>, Failure> {
    let listed = match endpoint.kind {
        Kind::OpenAi => openai(endpoint, key, http).list_models().await,
        Kind::Anthropic => anthropic(endpoint, key, http).list_models().await,
    };
    let models = listed.map_err(|e| failure(&e))?;
    Ok(models.into_iter().map(|m| ModelInfo { name: m.name.filter(|n| *n != m.id), context: m.context_length, id: m.id }).collect())
}

/// Why a request did not give what was asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Failure {
    /// as the user is told
    pub why: String,
    /// no answer came at all (no such host, a refused or lost connection, a server that
    /// went silent): the endpoint is not there just now. An answer that is an error (a key
    /// it refuses, a model it does not know) is none of this: the endpoint is there.
    pub unreachable: bool,
}

impl Failure {
    /// A failure that is none of the endpoint's.
    pub(crate) fn ours(why: String) -> Failure {
        Failure { why, unreachable: false }
    }
}

pub(crate) fn failure(e: &ProviderError) -> Failure {
    Failure { why: e.to_string(), unreachable: matches!(e, ProviderError::Http(_) | ProviderError::Stalled(_)) }
}
