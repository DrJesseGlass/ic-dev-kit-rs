//! ICRC-21 consent messages and the ICRC-10 standards list (requires the
//! `icrc21` feature): the types, as the standards spell them, and the answer
//! built from a canister's descriptions of its methods.
//!
//! A wallet that signs on a user's behalf (through ICRC-49, say) asks the
//! target canister, before it signs, for a sentence a person can read: what
//! this call does, with its actual arguments decoded. Without one a careful
//! wallet refuses to sign at all, which is the right default: a signature
//! over bytes the signer cannot read is blind signing.
//!
//! A canister describes its own methods, each a [`Describe`], and answers
//! with [`consent_message`]. The list is closed: a method no description
//! covers gets `UnsupportedCanisterCall`, so the wallet refuses it rather
//! than showing a vague message, and a call the method would refuse is best
//! refused here too ([`unavailable`]). The text should say what the call
//! does to what the person holds, since that is what they consent to.
//!
//! ```rust,no_run
//! use ic_dev_kit_rs::icrc21::{self, args, ConsentMessageRequest, ConsentMessageResponse,
//!     Icrc21Error, Standard};
//!
//! fn describe(method: &str, arg: &[u8]) -> Option<Result<String, Icrc21Error>> {
//!     Some(match method {
//!         "vote" => args::<(String, bool)>(arg, method).map(|(poll, yes)| {
//!             format!("Vote {} on the poll \"{poll}\".", if yes { "yes" } else { "no" })
//!         }),
//!         _ => return None,
//!     })
//! }
//!
//! #[ic_cdk::update]
//! fn icrc21_canister_call_consent_message(req: ConsentMessageRequest) -> ConsentMessageResponse {
//!     icrc21::consent_message(req, "polls", &[describe])
//! }
//!
//! #[ic_cdk::query]
//! fn icrc10_supported_standards() -> Vec<Standard> {
//!     icrc21::supported_standards()
//! }
//! ```
//!
//! The consent method is an update anyone may send, wallets before their
//! user has signed in among them, and its argument carries another call's:
//! with the `ingress` feature, give it a `Rule::Open` bounded by the largest
//! argument it describes, with room for the request around it.

use candid::{CandidType, Deserialize, Nat};

// --- ICRC-10 -----------------------------------------------------------------

/// A standard a canister supports, as `icrc10_supported_standards` lists it.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Standard {
    /// Its name: `ICRC-21`.
    pub name: String,
    /// Where it is specified.
    pub url: String,
}

impl Standard {
    /// ICRC-`n`, with its specification in the dfinity/ICRC repository.
    pub fn icrc(n: u32) -> Standard {
        Standard {
            name: format!("ICRC-{n}"),
            url: format!("https://github.com/dfinity/ICRC/blob/main/ICRCs/ICRC-{n}/ICRC-{n}.md"),
        }
    }
}

/// ICRC-10 and ICRC-21, which a canister answering consent messages
/// supports. A canister that supports others adds them.
pub fn supported_standards() -> Vec<Standard> {
    vec![Standard::icrc(10), Standard::icrc(21)]
}

// --- ICRC-21 types, field names as the standard spells them ------------------

/// The language and time zone a wallet asks for.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ConsentMessageMetadata {
    /// A BCP-47 language tag.
    pub language: String,
    /// The user's offset from UTC, in minutes.
    pub utc_offset_minutes: Option<i16>,
}

/// The display a message is shown on.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum DeviceSpec {
    /// A screen that lays text out itself.
    GenericDisplay,
    /// A hardware wallet's display: pages of short lines.
    LineDisplay {
        /// How wide a line is, in characters.
        characters_per_line: u16,
        /// How many lines a page holds.
        lines_per_page: u16,
    },
}

/// How a wallet wants the message.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ConsentMessageSpec {
    /// Its language and time zone.
    pub metadata: ConsentMessageMetadata,
    /// Its display; `None` for a generic one.
    pub device_spec: Option<DeviceSpec>,
}

/// The call a wallet is about to sign.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ConsentMessageRequest {
    /// The method it calls.
    pub method: String,
    /// Its candid-encoded arguments.
    pub arg: Vec<u8>,
    /// How the message is wanted.
    pub user_preferences: ConsentMessageSpec,
}

/// One page of a line display.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// Its lines, each at most a line's width.
    pub lines: Vec<String>,
}

/// The message, in the form the display takes.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum ConsentMessage {
    /// One text.
    GenericDisplayMessage(String),
    /// Pages of lines.
    LineDisplayMessage {
        /// The pages, in order.
        pages: Vec<Page>,
    },
}

/// The answer: the message, and the language it is in.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ConsentInfo {
    /// The message.
    pub consent_message: ConsentMessage,
    /// Its language, and the time zone it was written for.
    pub metadata: ConsentMessageMetadata,
}

/// Why there is no message.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ErrorInfo {
    /// What the wallet shows.
    pub description: String,
}

/// The refusals the standard names.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum Icrc21Error {
    /// The canister describes no such call, and it is not to be signed.
    UnsupportedCanisterCall(ErrorInfo),
    /// The call cannot be described: its arguments do not decode, or the
    /// method would refuse it.
    ConsentMessageUnavailable(ErrorInfo),
    /// The canister asks to be paid for the message.
    InsufficientPayment(ErrorInfo),
    /// Anything else.
    GenericError {
        /// The canister's own code.
        error_code: Nat,
        /// What the wallet shows.
        description: String,
    },
}

/// What `icrc21_canister_call_consent_message` returns.
pub type ConsentMessageResponse = Result<ConsentInfo, Icrc21Error>;

/// A canister's descriptions: the text for `method` called with the
/// candid-encoded `arg`, `None` for a method it does not describe.
pub type Describe = fn(&str, &[u8]) -> Option<Result<String, Icrc21Error>>;

// --- the answer --------------------------------------------------------------

/// The consent message for the request, from the descriptions in turn; a
/// method none describes is refused, not described vaguely. `canister` is
/// the name the refusal gives the canister.
///
/// The text comes in English, whatever language was asked for, and the
/// answer says so.
pub fn consent_message(
    req: ConsentMessageRequest,
    canister: &str,
    describe: &[Describe],
) -> ConsentMessageResponse {
    let text = describe
        .iter()
        .find_map(|d| d(&req.method, &req.arg))
        .unwrap_or_else(|| {
            Err(Icrc21Error::UnsupportedCanisterCall(ErrorInfo {
                description: format!(
                    "{canister} has no consent message for \"{}\"; it will not be signed blind",
                    req.method
                ),
            }))
        })?;
    let consent_message = match req.user_preferences.device_spec {
        Some(DeviceSpec::LineDisplay {
            characters_per_line,
            lines_per_page,
        }) => ConsentMessage::LineDisplayMessage {
            pages: paginate(&text, characters_per_line as usize, lines_per_page as usize),
        },
        _ => ConsentMessage::GenericDisplayMessage(text),
    };
    Ok(ConsentInfo {
        consent_message,
        metadata: ConsentMessageMetadata {
            language: "en".to_string(),
            utc_offset_minutes: req.user_preferences.metadata.utc_offset_minutes,
        },
    })
}

/// The arguments of `method`, or the error the wallet shows when they do not
/// decode.
pub fn args<'a, T: candid::utils::ArgumentDecoder<'a>>(
    arg: &'a [u8],
    method: &str,
) -> Result<T, Icrc21Error> {
    candid::decode_args::<T>(arg).map_err(|e| {
        Icrc21Error::ConsentMessageUnavailable(ErrorInfo {
            description: format!("the arguments to {method} could not be decoded: {e}"),
        })
    })
}

/// A call the method would refuse is not described: the wallet shows why.
pub fn unavailable(method: &str, e: String) -> Icrc21Error {
    Icrc21Error::ConsentMessageUnavailable(ErrorInfo {
        description: format!("{method}: {e}"),
    })
}

/// The first `n` characters of `s` with an ellipsis, or all of it if it is
/// that short. Counts characters, not bytes: the arguments this trims come
/// from the caller and need not be ASCII.
pub fn prefix(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        format!("{}...", s.chars().take(n).collect::<String>())
    } else {
        s.to_string()
    }
}

/// `text` wrapped at word boundaries into lines of at most `width`
/// characters, grouped into pages of `per_page` lines. A word longer than a
/// line is split rather than dropped; a zero width or page size is taken as
/// one. Width is counted in characters, never bytes: an argument the text
/// names may be non-ASCII, and slicing one inside a character would trap
/// the consent call.
pub fn paginate(text: &str, width: usize, per_page: usize) -> Vec<Page> {
    let width = width.max(1);
    let per_page = per_page.max(1);
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    let mut line_chars = 0usize;
    for word in text.split_whitespace() {
        let chars: Vec<char> = word.chars().collect();
        // A word longer than a line goes out in whole lines, and what is
        // left of it, a line's worth or less, is laid out as a word. The
        // whole lines are counted, not cut off the front one at a time: each
        // cut would move the rest of the word, so a long word on a narrow
        // display would cost the square of its length, and the request names
        // both.
        let mut word = &chars[..];
        if word.len() > width {
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
                line_chars = 0;
            }
            let (whole, rest) = word.split_at((word.len() - 1) / width * width);
            lines.extend(whole.chunks(width).map(|c| c.iter().collect::<String>()));
            word = rest;
        }
        if line.is_empty() {
            line.extend(word.iter());
            line_chars = word.len();
        } else if line_chars + 1 + word.len() <= width {
            line.push(' ');
            line.extend(word.iter());
            line_chars += 1 + word.len();
        } else {
            lines.push(std::mem::replace(&mut line, word.iter().collect()));
            line_chars = word.len();
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
        .chunks(per_page)
        .map(|c| Page { lines: c.to_vec() })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn only_ping(method: &str, arg: &[u8]) -> Option<Result<String, Icrc21Error>> {
        (method == "ping")
            .then(|| args::<(String,)>(arg, method).map(|(what,)| format!("Ping {what}.")))
    }

    fn request(
        method: &str,
        arg: Vec<u8>,
        device_spec: Option<DeviceSpec>,
    ) -> ConsentMessageRequest {
        ConsentMessageRequest {
            method: method.into(),
            arg,
            user_preferences: ConsentMessageSpec {
                metadata: ConsentMessageMetadata {
                    language: "fr".into(),
                    utc_offset_minutes: Some(-240),
                },
                device_spec,
            },
        }
    }

    /// The descriptions are asked in turn; a method none describes is
    /// refused by name, and arguments that do not decode are an error, not a
    /// guess. The answer is English whatever was asked for.
    #[test]
    fn a_method_no_description_covers_is_refused_by_name() {
        let arg = candid::encode_args(("there",)).unwrap();
        let generic = Some(DeviceSpec::GenericDisplay);
        let info = consent_message(
            request("ping", arg.clone(), generic),
            "pinger",
            &[only_ping],
        )
        .unwrap();
        assert_eq!(
            info.consent_message,
            ConsentMessage::GenericDisplayMessage("Ping there.".into())
        );
        assert_eq!(info.metadata.language, "en");
        assert_eq!(info.metadata.utc_offset_minutes, Some(-240));
        let err = consent_message(request("drain", arg.clone(), None), "pinger", &[only_ping])
            .unwrap_err();
        assert_eq!(
            err,
            Icrc21Error::UnsupportedCanisterCall(ErrorInfo {
                description:
                    "pinger has no consent message for \"drain\"; it will not be signed blind"
                        .into()
            })
        );
        let seven = candid::encode_args((7u64,)).unwrap();
        let err =
            consent_message(request("ping", seven, None), "pinger", &[only_ping]).unwrap_err();
        assert!(
            matches!(err, Icrc21Error::ConsentMessageUnavailable(ErrorInfo { ref description }) if description.contains("ping"))
        );
        assert!(consent_message(request("ping", arg, None), "pinger", &[]).is_err());
    }

    #[test]
    fn line_display_wraps_at_words_and_pages_by_lines() {
        let text = "Create the repository \"ic-vote\". You become its owner, and the creation fee is charged to your balance.";
        let pages = paginate(text, 20, 3);
        assert!(!pages.is_empty());
        let mut all = Vec::new();
        for page in &pages {
            assert!(page.lines.len() <= 3);
            for l in &page.lines {
                assert!(l.chars().count() <= 20, "line too long: {l:?}");
                assert!(!l.starts_with(' ') && !l.ends_with(' '));
                all.push(l.clone());
            }
        }
        // Nothing lost in wrapping: the words come back in order.
        assert_eq!(all.join(" "), text);
        // A word longer than a line is split, not dropped.
        let pages = paginate("abcdefghijklmnopqrstuvwxyz end", 10, 5);
        assert_eq!(
            pages[0].lines,
            vec!["abcdefghij", "klmnopqrst", "uvwxyz end"]
        );
        // One of exactly so many lines leaves no empty line behind, and one
        // met mid-line starts on a line of its own.
        assert_eq!(paginate("abcdef", 3, 5)[0].lines, vec!["abc", "def"]);
        assert_eq!(
            paginate("ab abcdefg h", 3, 9)[0].lines,
            vec!["ab", "abc", "def", "g h"]
        );
        // A long word on the narrowest display is its length in work: at the
        // square of it this one is some hundred billion bytes moved.
        let long = "x".repeat(400_000);
        let pages = paginate(&long, 1, 1000);
        let lines: usize = pages.iter().map(|p| p.lines.len()).sum();
        assert_eq!((pages.len(), lines), (400, 400_000));
        // The request's device spec picks the form.
        let arg = candid::encode_args(("a longer name than a line",)).unwrap();
        let narrow = Some(DeviceSpec::LineDisplay {
            characters_per_line: 8,
            lines_per_page: 2,
        });
        let info = consent_message(request("ping", arg, narrow), "pinger", &[only_ping]).unwrap();
        let ConsentMessage::LineDisplayMessage { pages } = info.consent_message else {
            panic!("expected line display")
        };
        assert!(pages
            .iter()
            .all(|p| p.lines.len() <= 2 && p.lines.iter().all(|l| l.chars().count() <= 8)));
    }

    #[test]
    fn line_display_splits_non_ascii_text_on_character_boundaries() {
        // A path or a name is whatever the caller typed. Wrapping must count
        // characters: a byte index landing inside a multibyte character would
        // trap the consent call and leave the wallet blind.
        let text = "On every push, install \u{e9}t\u{e9}/\u{4f60}\u{597d}/\u{1f680}\u{1f680}app.wasm into its app canister.";
        for width in 1..=12 {
            let pages = paginate(text, width, 4);
            let lines: Vec<&String> = pages.iter().flat_map(|p| p.lines.iter()).collect();
            assert!(
                lines.iter().all(|l| l.chars().count() <= width),
                "width {width}: {lines:?}"
            );
            let rejoined: String = lines
                .iter()
                .map(|l| l.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            assert_eq!(
                rejoined.replace(' ', ""),
                text.replace(' ', ""),
                "width {width}"
            );
        }
        // The same goes for the trimmed identifiers.
        assert_eq!(
            prefix("\u{4f60}\u{597d}\u{1f680}\u{e9}t\u{e9}", 4),
            "\u{4f60}\u{597d}\u{1f680}\u{e9}..."
        );
        assert_eq!(prefix("\u{4f60}\u{597d}", 4), "\u{4f60}\u{597d}");
    }

    #[test]
    fn standards_list_names_both() {
        let names: Vec<String> = supported_standards().into_iter().map(|s| s.name).collect();
        assert_eq!(names, vec!["ICRC-10", "ICRC-21"]);
        assert_eq!(
            Standard::icrc(1).url,
            "https://github.com/dfinity/ICRC/blob/main/ICRCs/ICRC-1/ICRC-1.md"
        );
    }
}
