//! What the app and the helper that drives a browser (`notes-vault-web`, Linux) tell each
//! other: one JSON value on a line, each way (LINUXWEBVIEWPLAN §4.2). The app starts the
//! helper for one request, says `Start`, then one message at a time, each answered once:
//! `Load` with `Loaded`, `Eval` with `Value`, `Shoot` with `Shot` — or any of them with
//! `Failed`. `End` (or its stdin closing) ends the browser and the helper. The helper holds
//! no rules and no state machine: those are `crate::Host`'s.
use base64::Engine as _;
use serde::{Deserialize, Serialize};

/// The browser program the helper drives.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Driver {
    /// Ladybird, through its WebDriver (`ladybird-driver`)
    Ladybird,
    /// Obscura, run once for the request (`obscura fetch`): it loads, runs the script and
    /// takes the picture in one go, so it is told those at `Start` (LINUXWEBVIEWPLAN §9)
    Obscura,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ToHelper {
    /// Start `driver`, the program at `program`, with a window of `width` × `height`.
    /// `script` and `shot`: what the request will ask of the page once it has loaded (the
    /// script of `Eval`, and a picture: of all of it or not), told ahead for a driver that
    /// does all of it with the load; one that does each when it is asked leaves them.
    /// `languages`: those the browser asks pages in, the one most wanted first (the app's,
    /// `i18n::web_languages`); none: the browser's own.
    Start {
        driver: Driver,
        program: String,
        width: u32,
        height: u32,
        script: Option<String>,
        shot: Option<bool>,
        #[serde(default)]
        languages: Vec<String>,
    },
    /// Load the page at `url`; `local`: a search with the user's own engine
    /// (`notes_core::web::Request::local`), which may be on this machine or its network.
    Load {
        url: String,
        #[serde(default)]
        local: bool,
    },
    /// Run `script` (a function, called) on the page.
    Eval { script: String },
    /// Take a picture of the page: what the window shows of it, or all of it.
    Shoot { whole: bool },
    /// End the browser, and the helper.
    End,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FromHelper {
    /// The page has loaded, at this address (after its redirects).
    Loaded { url: String },
    /// What the script gave, as JSON text.
    Value { json: String },
    /// The picture, PNG in base64 (`FromHelper::shot`, `FromHelper::png`), and the address
    /// the page stood at while it was taken.
    Shot { png: String, url: String },
    /// What was asked could not be done: why, in a sentence.
    Failed { text: String },
}

impl FromHelper {
    /// The answer that gives the picture `png` of the page at `url`.
    pub fn shot(png: &[u8], url: &str) -> FromHelper {
        FromHelper::Shot {
            png: base64::engine::general_purpose::STANDARD.encode(png),
            url: url.into(),
        }
    }

    /// The picture of a `Shot`, as bytes; none for anything else, or text that is no base64.
    pub fn png(&self) -> Option<Vec<u8>> {
        match self {
            FromHelper::Shot { png, .. } => {
                base64::engine::general_purpose::STANDARD.decode(png).ok()
            }
            _ => None,
        }
    }

    /// What it tells, as a browser tells it (`crate::Event`).
    pub fn event(self) -> crate::Event {
        match self {
            FromHelper::Loaded { url } => crate::Event::Loaded { url },
            FromHelper::Value { json } => crate::Event::Value(Ok(json)),
            shot @ FromHelper::Shot { .. } => {
                let bytes = shot.png();
                let FromHelper::Shot { url, .. } = shot else {
                    unreachable!("a shot")
                };
                crate::Event::Shot(
                    bytes
                        .map(|bytes| crate::Taken { url, bytes })
                        .ok_or_else(|| "The picture could not be read.".to_string()),
                )
            }
            FromHelper::Failed { text } => crate::Event::Failed(text),
        }
    }
}

/// A message as a line: its JSON, without a line break in it (one is added by the writer).
pub fn line<T: Serialize>(message: &T) -> String {
    serde_json::to_string(message).unwrap_or_default()
}

/// A line as a message; none where it is none.
pub fn parse<T: for<'de> Deserialize<'de>>(line: &str) -> Option<T> {
    serde_json::from_str(line.trim()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_message_goes_through_a_line_as_it_is() {
        let to = [
            ToHelper::Start {
                driver: Driver::Ladybird,
                program: "/opt/ladybird/bin/ladybird-driver".into(),
                width: 1280,
                height: 800,
                script: None,
                shot: None,
                languages: vec!["de-DE".into(), "de".into(), "en".into()],
            },
            ToHelper::Start {
                driver: Driver::Obscura,
                program: "/usr/bin/obscura".into(),
                width: 1280,
                height: 800,
                script: Some(crate::extract_call()),
                shot: Some(true),
                languages: vec![],
            },
            ToHelper::Load {
                url: "https://example.org/a?b=1&c=\"2\"".into(),
                local: false,
            },
            ToHelper::Load {
                url: "http://192.168.1.2/search?q=a".into(),
                local: true,
            },
            ToHelper::Eval {
                script: crate::extract_call(),
            },
            ToHelper::Shoot { whole: false },
            ToHelper::End,
        ];
        for message in to {
            let line = line(&message);
            assert!(!line.contains('\n'), "{line}");
            assert_eq!(parse::<ToHelper>(&line), Some(message), "{line}");
        }
        let png = [0x89, b'P', b'N', b'G', 0, 255, 10, 13];
        let from = [
            FromHelper::Loaded {
                url: "https://example.org/".into(),
            },
            FromHelper::Value {
                json: "{\"title\":\"A\\nB\"}".into(),
            },
            FromHelper::shot(&png, "https://example.org/"),
            FromHelper::Failed {
                text: "The driver did not answer.".into(),
            },
        ];
        for message in from {
            let line = line(&message);
            assert!(!line.contains('\n'), "{line}");
            assert_eq!(parse::<FromHelper>(&line), Some(message), "{line}");
        }
        // the lines as they are written
        assert_eq!(line(&ToHelper::End), "\"end\"");
        assert_eq!(
            line(&ToHelper::Shoot { whole: true }),
            "{\"shoot\":{\"whole\":true}}"
        );
        let url = "https://example.org/a";
        assert_eq!(FromHelper::shot(&png, url).png(), Some(png.to_vec()));
        assert_eq!(
            FromHelper::shot(&png, url).event(),
            crate::Event::Shot(Ok(crate::Taken {
                url: url.into(),
                bytes: png.to_vec()
            }))
        );
        assert!(matches!(
            FromHelper::Shot {
                png: "%%".into(),
                url: url.into()
            }
            .event(),
            crate::Event::Shot(Err(_))
        ));
        assert_eq!(parse::<FromHelper>("not json"), None);
        // (a line of a helper before `local`)
        assert_eq!(
            parse::<ToHelper>("{\"load\":{\"url\":\"https://example.org/\"}}"),
            Some(ToHelper::Load {
                url: "https://example.org/".into(),
                local: false
            })
        );
    }
}
