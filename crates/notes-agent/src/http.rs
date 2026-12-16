//! How rig's requests travel: over `ureq`, the blocking HTTP client the build has already.
//! rig sends through a trait of three methods (`HttpClientExt`); this is
//! our implementation of it, and the only file that knows `ureq`.
//!
//! `ureq` blocks, rig's futures must not: each request runs on a thread of its own, which
//! hands what it reads to the future through a channel. A streamed reply is handed on chunk
//! by chunk, as the server sends it.
//!
//! One `Ureq` is made per turn. Stopping the turn (`Ureq::stop`) closes its connections,
//! which ends a read that waits for the server at once: the request thread ends, and the
//! server sees the connection go and stops generating.
use futures::channel::{mpsc, oneshot};
use rig_core::http_client::{
    Bytes, Error, HttpClientExt, LazyBody, MultipartForm, Request, Response, Result,
    StreamingResponse,
};
use std::io::Read;
use std::time::Duration;

/// How long a connection may take to be made. Nothing bounds how long an answer takes: a
/// model may think for minutes, and a turn is ended by the user or by rig's own idle limit.
const CONNECT: Duration = Duration::from_secs(30);

/// How much of a reply that is no stream is read: a list of models, an error's text.
const MAX_BODY: u64 = 16 << 20;

/// How much is read of a streamed reply at once.
const CHUNK: usize = 16 << 10;

/// The connections of one turn.
#[derive(Clone)]
pub(crate) struct Ureq {
    agent: ureq::Agent,
}

impl Ureq {
    pub(crate) fn new() -> Ureq {
        // (a status that is no success is an answer to read, not an error to lose the body of)
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_connect(Some(CONNECT))
            .build();
        Ureq {
            agent: ureq::Agent::new_with_config(config),
        }
    }

    /// Close every connection of this turn, also one a thread reads from just now: its
    /// read ends with an error. Nothing can be sent through this afterwards.
    pub(crate) fn stop(&self) {
        self.agent.clone().shutdown();
    }
}

/// What goes wrong on the way, handed about in a box: rig's error carries the headers and
/// the text of a refused request, and is large.
type Tried<T> = std::result::Result<T, Box<Error>>;

/// What `ureq` could not do, as rig tells such failures apart: one that may pass when the
/// same request is sent again, or one that will not.
fn failed(e: ureq::Error) -> Box<Error> {
    Box::new(match e {
        ureq::Error::Io(_)
        | ureq::Error::Timeout(_)
        | ureq::Error::HostNotFound
        | ureq::Error::ConnectionFailed
        | ureq::Error::BodyStalled => Error::transient(e),
        e => Error::permanent(e),
    })
}

/// Send `req` and wait for the head of the answer. An answer that is no success is the
/// error it tells of, with its status, headers and text.
fn open(agent: &ureq::Agent, req: Request<Bytes>) -> Tried<Response<ureq::Body>> {
    let (parts, body) = req.into_parts();
    let response = agent
        .run(Request::from_parts(parts, body.to_vec()))
        .map_err(failed)?;
    if response.status().is_success() {
        return Ok(response);
    }
    let (parts, body) = response.into_parts();
    let text = body
        .into_with_config()
        .limit(MAX_BODY)
        .read_to_vec()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    Err(Box::new(Error::non_success_with_details(
        parts.status,
        parts.headers,
        text,
    )))
}

/// A thread for one request.
fn on_thread(work: impl FnOnce() + Send + 'static) -> Tried<()> {
    std::thread::Builder::new()
        .name("notes-agent-http".into())
        .spawn(work)
        .map(|_| ())
        .map_err(|e| Box::new(Error::transient(e)))
}

/// The thread of a request ended without an answer: it cannot have, short of a panic.
fn gone() -> Error {
    Error::transient("the request ended without an answer")
}

impl HttpClientExt for Ureq {
    fn send(
        &self,
        req: Request<Bytes>,
    ) -> impl Future<Output = Result<Response<LazyBody>>> + Send + 'static {
        let agent = self.agent.clone();
        async move {
            let (tx, rx) = oneshot::channel();
            on_thread(move || {
                let whole = open(&agent, req).and_then(|response| {
                    let (parts, body) = response.into_parts();
                    let bytes = body
                        .into_with_config()
                        .limit(MAX_BODY)
                        .read_to_vec()
                        .map_err(failed)?;
                    Ok((parts, Bytes::from(bytes)))
                });
                let _ = tx.send(whole);
            })
            .map_err(|e| *e)?;
            let (parts, bytes) = rx.await.map_err(|_| gone())?.map_err(|e| *e)?;
            let body: LazyBody = Box::pin(async move { Ok(bytes) });
            Ok(Response::from_parts(parts, body))
        }
    }

    /// rig sends files this way (transcription, images): nothing the agent does.
    fn send_multipart(
        &self,
        _: Request<MultipartForm>,
    ) -> impl Future<Output = Result<Response<LazyBody>>> + Send + 'static {
        std::future::ready(Err(Error::permanent(
            "multipart requests are not sent by Notes Vault",
        )))
    }

    fn send_streaming(
        &self,
        req: Request<Bytes>,
    ) -> impl Future<Output = Result<StreamingResponse>> + Send {
        let agent = self.agent.clone();
        async move {
            let (head, opened) = oneshot::channel();
            let (tx, chunks) = mpsc::unbounded::<Result<Bytes>>();
            let (head, opened): (oneshot::Sender<Tried<_>>, _) = (head, opened);
            on_thread(move || {
                let response = match open(&agent, req) {
                    Ok(response) => response,
                    Err(e) => {
                        let _ = head.send(Err(e));
                        return;
                    }
                };
                let (parts, body) = response.into_parts();
                if head.send(Ok(parts)).is_err() {
                    return;
                }
                let mut reader = body.into_reader();
                let mut buf = vec![0; CHUNK];
                loop {
                    // (a read gives what has arrived, and waits only while nothing has)
                    let chunk = match reader.read(&mut buf) {
                        Ok(0) => return,
                        Ok(n) => Ok(Bytes::copy_from_slice(&buf[..n])),
                        Err(e) => Err(Error::transient(e)),
                    };
                    // (after an error nothing more is read; and where nobody reads on, the turn
                    // was stopped: the connection goes with `reader`)
                    let last = chunk.is_err();
                    if tx.unbounded_send(chunk).is_err() || last {
                        return;
                    }
                }
            })
            .map_err(|e| *e)?;
            let parts = opened.await.map_err(|_| gone())?.map_err(|e| *e)?;
            let body: rig_core::http_client::BoxedStream = Box::pin(chunks);
            Ok(Response::from_parts(parts, body))
        }
    }
}
