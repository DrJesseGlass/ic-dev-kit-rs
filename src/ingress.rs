//! The ingress filter (`canister_inspect_message`): which signed messages a
//! canister takes in at all (requires the `ingress` feature).
//!
//! A canister pays for every ingress message it accepts, by its bytes,
//! whether or not the call then does anything: a call its guard refuses, or
//! one whose argument does not decode, costs it the same as one that runs.
//! Without a filter anyone can send any update method a 2 MiB argument, as
//! often as the subnet lets them, and the canister pays for each. The filter
//! runs before that charge, on one replica, and costs the canister nothing;
//! what it refuses is never charged.
//!
//! A canister gives each of its methods a [`Rule`], and a method without one
//! is refused. The rules refuse only what the call would refuse anyway, or
//! could do nothing with: a method only another canister calls, an
//! operator's method from anyone else, the anonymous principal where a call
//! needs a caller, an argument larger than the method's bound, and a caller
//! the canister finds has no standing for the call ([`Filter`]).
//!
//! It is not an access check. A call from another canister never passes
//! through it, and a replica that skips it is not caught: every guard and
//! every check a method makes stays where it is. What is left after it is
//! the price of a message that is taken, which no filter removes: its fixed
//! part, and its bytes up to the bounds of the rules.
//!
//! ```rust,no_run
//! use candid::Principal;
//! use ic_dev_kit_rs::ingress::{self, Filter, Rule::{self, *}};
//!
//! const RULES: &[(&str, Rule)] = &[
//!     ("notify", NotIngress("only the ledger may call this")),
//!     ("set_config", Operator),
//!     ("create_poll", SignedIn(4 << 10)),
//!     ("vote", Member(1 << 10)),
//!     ("get_poll", Query(1 << 10)),
//! ];
//!
//! struct Polls;
//!
//! impl Filter for Polls {
//!     fn rule(&self, method: &str) -> Option<Rule> {
//!         ingress::find(RULES, method)
//!     }
//!     fn is_operator(&self, who: &Principal) -> bool {
//!         ic_cdk::api::is_controller(who)
//!     }
//!     fn signed_in(&self, method: &str, who: &Principal, _arg: &[u8]) -> Result<(), String> {
//!         // create_poll: an account that covers the fee, say.
//!         Err(format!("{method}: {who} has no account"))
//!     }
//!     fn member(&self, method: &str, who: &Principal, poll: &str) -> Result<(), String> {
//!         // vote: one of the poll's voters.
//!         Err(format!("{method}: {who} has no vote in {poll}"))
//!     }
//! }
//!
//! #[ic_cdk::inspect_message]
//! fn inspect_message() {
//!     ingress::inspect_message(&Polls);
//! }
//! ```
//!
//! A canister's tests hold its rules to its `.did` with [`against_did`] and
//! [`stale`].

use crate::http::HttpRequest;
use candid::Principal;

/// Who may send a method as an ingress message, and how large its argument
/// may be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// Nobody: only canisters call it. The text is the refusal.
    NotIngress(&'static str),
    /// Operators ([`Filter::is_operator`]), with an argument of any size.
    Operator,
    /// Anyone but the anonymous principal, with an argument of at most this
    /// many bytes, whom the canister then finds to have standing for the
    /// call ([`Filter::signed_in`]).
    SignedIn(usize),
    /// The same, for a call on the thing its first argument, a text, names:
    /// the canister is asked whether the caller has a part in it
    /// ([`Filter::member`]).
    Member(usize),
    /// Anyone, the anonymous principal included, with an argument of at most
    /// this many bytes: a query, which may be sent as an update for a
    /// certified answer.
    Query(usize),
    /// The same, for an update anyone may send: an ICRC-21 consent message,
    /// which a wallet asks for before its user has signed in.
    Open(usize),
    /// Taken as far as the rules go: the canister reads the message itself
    /// ([`Filter::inspect`]), an operator's too. For a method whose argument
    /// says who may send it, as an HTTP request's token does.
    Inspect,
}

/// A canister's side of the filter: its rules, its operators, and its
/// answers on standing.
///
/// Each answer is a refusal of the method's own or a wider one: what the
/// filter refuses, the method would refuse. A method's own checks stay where
/// they are.
pub trait Filter {
    /// The method's rule; `None` for a method the canister does not list,
    /// which is refused.
    fn rule(&self, method: &str) -> Option<Rule>;

    /// Is `who` an operator (a controller, say, or one an admin allowlist
    /// names)? An operator is refused nothing here but a
    /// [`Rule::NotIngress`] method, and an [`Rule::Inspect`] one the
    /// canister refuses.
    fn is_operator(&self, who: &Principal) -> bool;

    /// Could a [`Rule::SignedIn`] call be for `who`, who is signed in and no
    /// operator? Refused unless the canister answers.
    fn signed_in(&self, method: &str, who: &Principal, arg: &[u8]) -> Result<(), String> {
        let _ = (who, arg);
        Err(format!("{method}: no one has standing for this call"))
    }

    /// Has `who`, signed in and no operator, a part in `of`, which a
    /// [`Rule::Member`] call's first argument names? Refused unless the
    /// canister answers.
    fn member(&self, method: &str, who: &Principal, of: &str) -> Result<(), String> {
        let _ = (who, of);
        Err(format!("{method}: no one has standing for this call"))
    }

    /// The canister's own reading of a [`Rule::Inspect`] message. Refused
    /// unless the canister answers.
    fn inspect(&self, method: &str, who: &Principal, arg: &[u8]) -> Result<(), String> {
        let _ = (who, arg);
        Err(format!("{method}: this canister takes no such call"))
    }
}

/// Is the message taken? `Err` is the refusal, as the caller reads it.
pub fn take(filter: &impl Filter, method: &str, who: &Principal, arg: &[u8]) -> Result<(), String> {
    let Some(rule) = filter.rule(method) else {
        return Err(format!("{method}: this canister takes no such call"));
    };
    let max = match rule {
        // Refused from operators too: the method would refuse them.
        Rule::NotIngress(why) => return Err(format!("{method}: {why}")),
        Rule::Inspect => return filter.inspect(method, who, arg),
        // An operator's argument is as large as the call needs (a module, a
        // source text), and an operator is refused nothing else here.
        _ if filter.is_operator(who) => return Ok(()),
        Rule::Operator => return Err(format!("{who} is not an operator of this canister")),
        Rule::SignedIn(_) | Rule::Member(_) if *who == Principal::anonymous() => {
            return Err(format!(
                "sign in first: the anonymous principal cannot call {method}"
            ));
        }
        Rule::SignedIn(max) | Rule::Member(max) | Rule::Query(max) | Rule::Open(max) => max,
    };
    if arg.len() > max {
        return Err(format!(
            "{method}: the argument is {} bytes, and a call of it carries at most {max}",
            arg.len()
        ));
    }
    match rule {
        Rule::SignedIn(_) => filter.signed_in(method, who, arg),
        Rule::Member(_) => {
            let of = first_text(arg)
                .ok_or_else(|| format!("{method}: the argument is not this call's"))?;
            filter.member(method, who, &of)
        }
        _ => Ok(()),
    }
}

/// The filter as a canister runs it, from its `#[ic_cdk::inspect_message]`:
/// the message is accepted if [`take`] takes it, and refused otherwise, with
/// the reason the caller reads.
pub fn inspect_message(filter: &impl Filter) {
    let method = ic_cdk::api::msg_method_name();
    let arg = ic_cdk::api::msg_arg_data();
    match take(filter, &method, &ic_cdk::api::msg_caller(), &arg) {
        Ok(()) => ic_cdk::api::accept_message(),
        Err(e) => ic_cdk::trap(e),
    }
}

/// Did a message from `caller` come through an ingress filter? A user's
/// call and a gateway's (anonymous) did; a canister's (an opaque principal)
/// did not, since no filter sees it, and it cost the callee no ingress.
pub fn taken_in(caller: &Principal) -> bool {
    caller.as_slice().last() != Some(&0x01)
}

/// The first argument of a call, when it is a text: what a
/// [`Rule::Member`] call names. `None` for an argument the method itself
/// could not read.
pub fn first_text(arg: &[u8]) -> Option<String> {
    candid::de::IDLDeserialize::new(arg)
        .ok()?
        .get_value::<String>()
        .ok()
}

/// A method's rule in a list.
pub fn find(rules: &[(&str, Rule)], method: &str) -> Option<Rule> {
    rules
        .iter()
        .find(|(name, _)| *name == method)
        .map(|(_, rule)| *rule)
}

/// What is wrong between a canister's `.did` and its rules, for its tests:
/// a method the service declares with no rule, which the filter would
/// refuse; a query that is not a [`Rule::Query`] or an operator's, or an
/// update that is a [`Rule::Query`]. Empty when they agree. A `.did` this
/// cannot read, one with no service say, is wrong too: it is not taken for
/// a service without methods.
pub fn against_did(did: &str, rule: impl Fn(&str) -> Option<Rule>) -> Vec<String> {
    let methods = match did_methods(did) {
        Ok(methods) => methods,
        Err(e) => return vec![e],
    };
    let mut wrong = Vec::new();
    for (method, query) in methods {
        match rule(&method) {
            None => wrong.push(format!("{method} has no rule")),
            Some(r @ Rule::Query(_)) if !query => {
                wrong.push(format!("{method} is an update, under {r:?}"))
            }
            Some(Rule::Query(_) | Rule::Operator) => {}
            Some(r) if query => wrong.push(format!("{method} is a query, under {r:?}")),
            Some(_) => {}
        }
    }
    wrong
}

/// The rules of a list that name no method of the `.did`, or name one twice.
/// Empty when there are none. A `.did` this cannot read is wrong, as for
/// [`against_did`].
pub fn stale(did: &str, rules: &[(&str, Rule)]) -> Vec<String> {
    let declared: Vec<String> = match did_methods(did) {
        Ok(methods) => methods.into_iter().map(|(m, _)| m).collect(),
        Err(e) => return vec![e],
    };
    let mut wrong = Vec::new();
    for (i, (name, _)) in rules.iter().enumerate() {
        if !declared.iter().any(|m| m == name) {
            wrong.push(format!("{name} is not in the .did"));
        }
        if rules[..i].iter().any(|(earlier, _)| earlier == name) {
            wrong.push(format!("{name} is listed twice"));
        }
    }
    wrong
}

/// The methods a `.did`'s service declares, each with whether it is a query
/// (`query` or `composite_query`), read as Candid reads them: any name,
/// quoted or not, and a declaration over as many lines as it takes, its
/// comments skipped. A service, or a method's type, may be a type's name.
/// `Err` for a `.did` this cannot read, one with no service among them.
fn did_methods(did: &str) -> Result<Vec<(String, bool)>, String> {
    use Token::{Name, Punct, Text};
    let tokens = tokens(did)?;
    let defs = declarations(&tokens);
    let actor = defs
        .iter()
        .copied()
        .find_map(|d| match d {
            [Name("service"), rest @ ..] => Some(rest),
            _ => None,
        })
        .ok_or("the .did declares no service")?;
    // `service name? : (init args) -> ...`
    let ty = match actor {
        [Name(_), Punct(b':'), ty @ ..] | [Punct(b':'), ty @ ..] => past_arrow(ty),
        _ => return Err("the .did's service is not `service : ...`".into()),
    };
    let body = match written(&defs, ty)? {
        [Punct(b'{'), body @ .., Punct(b'}')]
        | [Name("service"), Punct(b'{'), body @ .., Punct(b'}')] => body,
        _ => return Err("the .did's service is not `{ ... }`, or a type that is".into()),
    };
    declarations(body)
        .into_iter()
        .map(|method| {
            let (name, ty) = match method {
                [Name(name), Punct(b':'), ty @ ..] => (*name, ty),
                [Text(name), Punct(b':'), ty @ ..] if !name.contains('\\') => (*name, ty),
                [Text(name), ..] => {
                    return Err(format!(
                        "the .did quotes a method with an escape: \"{name}\""
                    ))
                }
                _ => return Err("the .did's service has a declaration not `name : type`".into()),
            };
            let ty = written(&defs, ty)?;
            let ty = ty.strip_prefix(&[Name("func")][..]).unwrap_or(ty);
            Ok((name.to_string(), is_query(ty)))
        })
        .collect()
}

/// A token of a `.did`. Its spaces and comments are not tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Token<'a> {
    /// A keyword, a name, or a number.
    Name(&'a str),
    /// A quoted name, as it is between its quotes.
    Text(&'a str),
    /// Any other character: `:`, `;`, `(`, `-`, `>` and the rest.
    Punct(u8),
}

/// The tokens of a `.did`.
fn tokens(did: &str) -> Result<Vec<Token<'_>>, String> {
    let b = did.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let start = i;
        i += 1;
        match b[start] {
            c if c.is_ascii_whitespace() => {}
            b'/' if b.get(i) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            // Candid's block comments nest.
            b'/' if b.get(i) == Some(&b'*') => {
                let mut depth = 1;
                i += 1;
                while depth > 0 {
                    match b.get(i..i + 2) {
                        Some(b"/*") => (depth, i) = (depth + 1, i + 2),
                        Some(b"*/") => (depth, i) = (depth - 1, i + 2),
                        Some(_) => i += 1,
                        None => return Err("the .did has a comment that is not closed".into()),
                    }
                }
            }
            b'"' => {
                loop {
                    match b.get(i) {
                        Some(b'"') => break,
                        Some(b'\\') => i += 2,
                        Some(_) => i += 1,
                        None => return Err("the .did has a quote that is not closed".into()),
                    }
                }
                out.push(Token::Text(&did[start + 1..i]));
                i += 1;
            }
            c if c.is_ascii_alphanumeric() || c == b'_' => {
                while b
                    .get(i)
                    .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
                {
                    i += 1;
                }
                out.push(Token::Name(&did[start..i]));
            }
            c => out.push(Token::Punct(c)),
        }
    }
    Ok(out)
}

/// How deep within brackets each token is, counted after it.
fn depths<'t, 'a>(tokens: &'t [Token<'a>]) -> impl Iterator<Item = (usize, &'t Token<'a>, i32)> {
    tokens.iter().enumerate().scan(0, |depth, (i, t)| {
        match t {
            Token::Punct(b'(' | b'{') => *depth += 1,
            Token::Punct(b')' | b'}') => *depth -= 1,
            _ => {}
        }
        Some((i, t, *depth))
    })
}

/// The declarations of a list, between its `;`s outside brackets; none
/// empty.
fn declarations<'t, 'a>(tokens: &'t [Token<'a>]) -> Vec<&'t [Token<'a>]> {
    let mut parts = Vec::new();
    let mut from = 0;
    for (i, t, depth) in depths(tokens) {
        if depth == 0 && *t == Token::Punct(b';') {
            parts.push(&tokens[from..i]);
            from = i + 1;
        }
    }
    parts.push(&tokens[from..]);
    parts.retain(|part| !part.is_empty());
    parts
}

/// A service's type past its init arguments, `(...) ->`, if it has them.
fn past_arrow<'t, 'a>(ty: &'t [Token<'a>]) -> &'t [Token<'a>] {
    depths(ty)
        .find(|&(i, t, depth)| {
            depth == 0 && *t == Token::Punct(b'-') && ty.get(i + 1) == Some(&Token::Punct(b'>'))
        })
        .map_or(ty, |(i, _, _)| &ty[i + 2..])
}

/// A type as it is written, past the type names that stand for it.
fn written<'t, 'a>(
    defs: &[&'t [Token<'a>]],
    mut ty: &'t [Token<'a>],
) -> Result<&'t [Token<'a>], String> {
    for _ in 0..=defs.len() {
        let [Token::Name(name)] = ty else {
            return Ok(ty);
        };
        ty = defs
            .iter()
            .copied()
            .find_map(|d| match d {
                [Token::Name("type"), Token::Name(n), Token::Punct(b'='), def @ ..]
                    if n == name =>
                {
                    Some(def)
                }
                _ => None,
            })
            .ok_or_else(|| format!("the .did does not define {name}"))?;
    }
    Err("the .did's types name each other in a ring".into())
}

/// Is a function type a query: `query` or `composite_query` outside its
/// brackets, where its annotations are?
fn is_query(ty: &[Token]) -> bool {
    depths(ty)
        .any(|(_, t, depth)| depth == 0 && matches!(t, Token::Name("query" | "composite_query")))
}

/// The request of an `http_request_update` argument without its body, which
/// is left where it is, with the body's length. A filter has a small budget:
/// a body of megabytes is stepped over, not copied, and the request's route
/// and headers are what it reads.
pub fn http_request_less_body(arg: &[u8]) -> Result<(HttpRequest, u64), String> {
    let head: Head = candid::decode_one(arg)
        .map_err(|e| format!("http_request_update: not an HTTP request ({e})"))?;
    let req = HttpRequest {
        method: head.method,
        url: head.url,
        headers: head.headers,
        body: Vec::new(),
    };
    Ok((req, head.body.0 as u64))
}

/// The gateway's request record, its body unread.
#[derive(candid::CandidType, serde::Deserialize)]
struct Head {
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: Unread,
}

/// A `vec nat8` stepped over in one move, not copied or walked byte by byte:
/// only its length is kept.
struct Unread(usize);

impl candid::CandidType for Unread {
    fn _ty() -> candid::types::Type {
        <Vec<u8> as candid::CandidType>::ty()
    }
    fn idl_serialize<S: candid::types::Serializer>(&self, serializer: S) -> Result<(), S::Error> {
        serializer.serialize_blob(&[])
    }
}

impl<'de> serde::Deserialize<'de> for Unread {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Skip;
        impl<'de> serde::de::Visitor<'de> for Skip {
            type Value = Unread;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a blob")
            }
            fn visit_bytes<E>(self, bytes: &[u8]) -> Result<Unread, E> {
                Ok(Unread(bytes.len()))
            }
        }
        d.deserialize_bytes(Skip)
    }
}

#[cfg(test)]
mod tests {
    use super::Rule::*;
    use super::*;

    const RULES: &[(&str, Rule)] = &[
        ("notify", NotIngress("only the ledger may call this")),
        ("set_config", Operator),
        ("create_poll", SignedIn(100)),
        ("vote", Member(100)),
        ("get_poll", Query(10)),
        ("consent", Open(50)),
        ("http_request_update", Inspect),
    ];

    /// A canister with one operator, one user who has an account, and one
    /// poll that user votes in, whose inspected calls carry a token.
    struct Polls;

    impl Filter for Polls {
        fn rule(&self, method: &str) -> Option<Rule> {
            find(RULES, method)
        }
        fn is_operator(&self, who: &Principal) -> bool {
            *who == operator()
        }
        fn signed_in(&self, method: &str, who: &Principal, _arg: &[u8]) -> Result<(), String> {
            if *who == user() {
                Ok(())
            } else {
                Err(format!("{method}: {who} has no account"))
            }
        }
        fn member(&self, method: &str, who: &Principal, of: &str) -> Result<(), String> {
            if *who == user() && of == "mine" {
                Ok(())
            } else {
                Err(format!("{method}: {who} has no part in {of}"))
            }
        }
        fn inspect(&self, method: &str, _who: &Principal, arg: &[u8]) -> Result<(), String> {
            if arg == b"token" {
                Ok(())
            } else {
                Err(format!("{method}: no token"))
            }
        }
    }

    /// The same rules, and no answers of its own.
    struct Silent;

    impl Filter for Silent {
        fn rule(&self, method: &str) -> Option<Rule> {
            find(RULES, method)
        }
        fn is_operator(&self, _who: &Principal) -> bool {
            false
        }
    }

    fn user() -> Principal {
        Principal::from_slice(&[7; 29])
    }

    fn stranger() -> Principal {
        Principal::from_slice(&[8; 29])
    }

    fn operator() -> Principal {
        Principal::from_slice(&[9; 29])
    }

    fn text(s: &str) -> Vec<u8> {
        candid::encode_one(s).unwrap()
    }

    #[test]
    fn a_method_without_a_rule_is_refused() {
        let e = take(&Polls, "no_such", &operator(), b"").unwrap_err();
        assert_eq!(e, "no_such: this canister takes no such call");
    }

    #[test]
    fn a_canisters_call_is_refused_from_everyone() {
        for who in [user(), operator()] {
            let e = take(&Polls, "notify", &who, b"").unwrap_err();
            assert_eq!(e, "notify: only the ledger may call this");
        }
    }

    #[test]
    fn an_operators_call_is_an_operators_alone() {
        assert_eq!(
            take(&Polls, "set_config", &operator(), &[0; 2 << 20]),
            Ok(())
        );
        let e = take(&Polls, "set_config", &user(), b"").unwrap_err();
        assert!(e.contains("is not an operator"), "{e}");
        assert!(take(&Polls, "set_config", &Principal::anonymous(), b"").is_err());
    }

    #[test]
    fn a_signed_in_call_needs_a_caller_a_small_argument_and_standing() {
        assert_eq!(take(&Polls, "create_poll", &user(), &[0; 100]), Ok(()));
        let e = take(&Polls, "create_poll", &user(), &[0; 101]).unwrap_err();
        assert_eq!(
            e,
            "create_poll: the argument is 101 bytes, and a call of it carries at most 100"
        );
        let e = take(&Polls, "create_poll", &Principal::anonymous(), b"").unwrap_err();
        assert!(e.starts_with("sign in first"), "{e}");
        let e = take(&Polls, "create_poll", &stranger(), b"").unwrap_err();
        assert!(e.contains("has no account"), "{e}");
        // An operator is bound by none of it, and not asked.
        assert_eq!(
            take(&Polls, "create_poll", &operator(), &[0; 2 << 20]),
            Ok(())
        );
    }

    #[test]
    fn a_members_call_is_on_what_its_first_argument_names() {
        assert_eq!(take(&Polls, "vote", &user(), &text("mine")), Ok(()));
        let e = take(&Polls, "vote", &user(), &text("theirs")).unwrap_err();
        assert!(e.contains("has no part in theirs"), "{e}");
        let e = take(&Polls, "vote", &user(), b"junk").unwrap_err();
        assert_eq!(e, "vote: the argument is not this call's");
        let big = candid::encode_args(("mine", vec![0u8; 100])).unwrap();
        assert!(take(&Polls, "vote", &user(), &big).is_err());
        assert!(take(&Polls, "vote", &Principal::anonymous(), &text("mine")).is_err());
        assert_eq!(take(&Polls, "vote", &operator(), &text("theirs")), Ok(()));
    }

    #[test]
    fn a_query_and_an_open_call_are_anyones_but_small() {
        for (method, max) in [("get_poll", 10), ("consent", 50)] {
            let anon = Principal::anonymous();
            assert_eq!(take(&Polls, method, &anon, &vec![0; max]), Ok(()));
            assert!(take(&Polls, method, &anon, &vec![0; max + 1]).is_err());
        }
    }

    #[test]
    fn an_inspected_call_is_the_canisters_to_read_an_operators_too() {
        let anon = Principal::anonymous();
        assert_eq!(take(&Polls, "http_request_update", &anon, b"token"), Ok(()));
        let e = take(&Polls, "http_request_update", &operator(), b"none").unwrap_err();
        assert_eq!(e, "http_request_update: no token");
    }

    #[test]
    fn a_canister_that_does_not_answer_takes_no_such_call() {
        let e = take(&Silent, "create_poll", &user(), b"").unwrap_err();
        assert_eq!(e, "create_poll: no one has standing for this call");
        let e = take(&Silent, "vote", &user(), &text("mine")).unwrap_err();
        assert_eq!(e, "vote: no one has standing for this call");
        let e = take(&Silent, "http_request_update", &user(), b"token").unwrap_err();
        assert_eq!(e, "http_request_update: this canister takes no such call");
        assert_eq!(take(&Silent, "get_poll", &user(), b""), Ok(()));
    }

    /// Only a canister's call came through no filter.
    #[test]
    fn a_canisters_call_was_not_taken_in() {
        let canister = Principal::from_text("ryjl3-tyaaa-aaaaa-aaaba-cai").unwrap();
        let user = Principal::self_authenticating([7u8; 44]);
        assert!(!taken_in(&canister));
        assert!(taken_in(&Principal::anonymous()) && taken_in(&user));
    }

    #[test]
    fn the_thing_a_call_names_is_its_first_argument() {
        let arg = candid::encode_args(("my-repo", 7u64, Some("why"))).unwrap();
        assert_eq!(first_text(&arg).as_deref(), Some("my-repo"));
        assert_eq!(first_text(&candid::encode_args((7u64, "x")).unwrap()), None);
        assert_eq!(first_text(&candid::encode_args(()).unwrap()), None);
        assert_eq!(first_text(b"junk"), None);
    }

    const DID: &str = "type T = record { a : text };\nservice : (InitArg) -> {\n  // a comment\n  read : (text) -> (T) query;\n  write : (T) -> ();\n  bench : (text) -> (T) query;\n}\n";

    #[test]
    fn a_did_and_its_rules_are_held_together() {
        let rules = [
            ("read", Query(10)),
            ("write", SignedIn(10)),
            ("bench", Operator),
        ];
        assert_eq!(against_did(DID, |m| find(&rules, m)), Vec::<String>::new());
        assert_eq!(stale(DID, &rules), Vec::<String>::new());
        // A method without a rule, a query a signed-in caller's, an update
        // under a query's rule.
        assert_eq!(
            against_did(DID, |m| find(&rules[..2], m)),
            ["bench has no rule"]
        );
        let swapped = [
            ("read", SignedIn(10)),
            ("write", Query(10)),
            ("bench", Operator),
        ];
        assert_eq!(
            against_did(DID, |m| find(&swapped, m)),
            [
                "read is a query, under SignedIn(10)",
                "write is an update, under Query(10)"
            ]
        );
        // A rule for a method that is gone, and one given twice.
        let more = [("read", Query(10)), ("gone", Query(10)), ("read", Operator)];
        assert_eq!(
            stale(DID, &more),
            ["gone is not in the .did", "read is listed twice"]
        );
    }

    /// Candid as `export_candid!` writes it, a wrapped line and names in
    /// camelCase among it, and as a person might: comments, quoted names,
    /// types that stand for a service or a method.
    const WRITTEN: &str = r#"type Named = func (text) -> () query;
type Actor = Service;
type Service = service {
  getCanisterLog : (CanisterLogRequest) -> (opt CanisterLogResponse) query;
  getCanistergeekInformation : (GetInformationRequest) -> (
      GetInformationResponse,
    ) query;
  // a comment; with (brackets) and a query in it
  updateCanistergeekInformation : (record { query : text; "a;b" : nat }) -> ();
  /* one /* within */ another */ "quoted name" : () -> () composite_query;
  named : Named;
  v2 : () -> () oneway;
};
service : (record { mode : text }) -> Actor
"#;

    #[test]
    fn a_did_is_read_as_candid_reads_it() {
        let methods = did_methods(WRITTEN).unwrap();
        let methods: Vec<(&str, bool)> = methods.iter().map(|(m, q)| (m.as_str(), *q)).collect();
        assert_eq!(
            methods,
            [
                ("getCanisterLog", true),
                ("getCanistergeekInformation", true),
                ("updateCanistergeekInformation", false),
                ("quoted name", true),
                ("named", true),
                ("v2", false),
            ]
        );
        // The service on the first line, its last method without a `;`.
        let did = "service : { greet : (text) -> (text) query }";
        assert_eq!(did_methods(did).unwrap(), [("greet".to_string(), true)]);
        // Each is held to its rule.
        let rules = [
            ("getCanisterLog", Query(10)),
            ("getCanistergeekInformation", Query(10)),
            ("updateCanistergeekInformation", Operator),
            ("quoted name", Query(10)),
            ("named", Query(10)),
            ("v2", SignedIn(10)),
        ];
        assert_eq!(
            against_did(WRITTEN, |m| find(&rules, m)),
            Vec::<String>::new()
        );
        assert_eq!(stale(WRITTEN, &rules), Vec::<String>::new());
        assert_eq!(
            against_did(WRITTEN, |m| find(&rules[1..], m)),
            ["getCanisterLog has no rule"]
        );
    }

    #[test]
    fn a_did_this_cannot_read_is_wrong_not_empty() {
        let rules = [("read", Query(10))];
        for (did, e) in [
            ("type T = text;\n", "the .did declares no service"),
            (
                "service : { m : Missing }",
                "the .did does not define Missing",
            ),
            (
                "type A = B;\ntype B = A;\nservice : A\n",
                "the .did's types name each other in a ring",
            ),
            (
                r#"service : { "a\nb" : () -> () }"#,
                r#"the .did quotes a method with an escape: "a\nb""#,
            ),
            (
                "service : { /* open }",
                "the .did has a comment that is not closed",
            ),
        ] {
            assert_eq!(against_did(did, |m| find(&rules, m)), [e], "{did}");
            assert_eq!(stale(did, &rules), [e], "{did}");
        }
    }

    /// The gateway's record as it sends it, with a field this side does not
    /// name.
    #[derive(candid::CandidType)]
    struct Sent {
        method: String,
        url: String,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
        certificate_version: Option<u16>,
    }

    #[test]
    fn the_request_is_read_without_its_body() {
        let sent = Sent {
            method: "POST".into(),
            url: "/r.git/git-receive-pack".into(),
            headers: vec![("Authorization".into(), "Basic aWM6dA==".into())],
            body: vec![0xAB; 2_000_000],
            certificate_version: Some(2),
        };
        let arg = candid::encode_one(&sent).unwrap();
        let (req, body_len) = http_request_less_body(&arg).unwrap();
        assert_eq!(
            (req.method.as_str(), req.url.as_str()),
            ("POST", "/r.git/git-receive-pack")
        );
        assert_eq!(req.headers, sent.headers);
        assert!(req.body.is_empty());
        assert_eq!(body_len, 2_000_000);
        // The canister's own type reads the same bytes.
        let whole: HttpRequest = candid::decode_one(&arg).unwrap();
        assert_eq!(whole.body.len(), 2_000_000);
    }

    #[test]
    fn what_is_not_a_request_is_refused() {
        assert!(http_request_less_body(b"junk").is_err());
        assert!(http_request_less_body(&candid::encode_one("text").unwrap()).is_err());
    }
}
