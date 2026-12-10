//! Awin's Publisher API with the bearer token: requests retried on Awin's
//! transient answers, and its errors mapped onto the family's exit codes.
//!
//! Written against `pk_cli_core::transport::Transport`, so the unit tests
//! drive it with an in-memory transport and the binary with
//! `pk_cli_http::BlockingTransport`, which follows no redirect: the token
//! never travels to another host.

use std::time::Duration;

use pk_cli_core::transport::{HttpRequest, HttpResponse, Transport};
use pk_cli_core::{block_on, CliError, Reason};
use pk_cli_secrets::Secret;
use serde_json::Value;

use crate::BIN;

/// Awin's API root.
pub const API_ROOT: &str = "https://api.awin.com";

/// How many times one request is tried on a 429 or a 5xx.
const ATTEMPTS: u32 = 3;

/// The longest a wait between tries may be. Awin counts its limit per
/// minute, so a wait of up to a minute is still worth it.
const MAX_WAIT: Duration = Duration::from_secs(60);

/// The code Awin gives when the publisher has no relationship with the
/// advertiser asked about, with a 401 or a 404 (seen 2026-12-10).
pub const MISSING_RELATIONSHIP: &str = "missing.relationship";

/// Awin refused the token: wrong, revoked, or for another account.
pub fn login_remedy() -> String {
    format!(
        "make a token in Awin (Settings, User settings, API credentials) and pipe it into `{BIN} \
         auth login --stdin`"
    )
}

/// The Publisher API as one token.
pub struct Client<'a, T: Transport> {
    transport: &'a T,
    root: String,
    token: Secret,
    /// How a wait between tries is spent; the tests pass one that returns.
    pub sleep: fn(Duration),
    /// Every request sent, method and path without the query, for
    /// `--verbose`.
    verbose: bool,
}

impl<'a, T: Transport> Client<'a, T> {
    pub fn new(transport: &'a T, root: impl Into<String>, token: Secret) -> Self {
        Client {
            transport,
            root: root.into(),
            token,
            sleep: std::thread::sleep,
            verbose: false,
        }
    }

    pub fn verbose(mut self, on: bool) -> Self {
        self.verbose = on;
        self
    }

    /// `path` under the API root.
    pub fn url(&self, path: &str) -> String {
        format!(
            "{}/{}",
            self.root.trim_end_matches('/'),
            path.trim_start_matches('/')
        )
    }

    /// One request with the token, retried on Awin's transient answers.
    /// Answers the raw response; an error status is mapped.
    pub fn send(&self, build: impl Fn() -> HttpRequest) -> Result<HttpResponse, CliError> {
        let resp = self.send_any(build)?;
        match resp.status {
            200..=299 => Ok(resp),
            _ => Err(api_error(&resp)),
        }
    }

    /// [`Client::send`], answering the last response whatever its status,
    /// for a caller that shows Awin's own error body (`awin api`). Only a
    /// request that never got an answer is an error here.
    pub fn send_any(&self, build: impl Fn() -> HttpRequest) -> Result<HttpResponse, CliError> {
        let mut attempt = 0;
        loop {
            attempt += 1;
            let mut req =
                build().header("Authorization", format!("Bearer {}", self.token.expose()));
            // JSON unless the request names its own type: the Enhanced feed
            // answers `Accept: application/json` with a 406.
            if !req
                .headers
                .iter()
                .any(|(n, _)| n.eq_ignore_ascii_case("accept"))
            {
                req = req.header("Accept", "application/json");
            }
            let req = req.user_agent(BIN, env!("CARGO_PKG_VERSION"));
            if self.verbose {
                // The path alone: a query can hold an account's ids.
                let path = req.url.split('?').next().unwrap_or("");
                eprintln!("{} {path}", req.method);
            }
            // Awin answers plain http without redirecting, so a token sent
            // that way would cross the network in clear: refuse it here.
            pk_cli_core::transport::require_secure_url(&req.url)?;
            let resp = block_on(self.transport.send(req))?;
            match resp.status {
                429 | 500 | 502 | 503 | 504 if attempt < ATTEMPTS => {
                    let wait =
                        resp.retry_after(crate::now() as i64)
                            .unwrap_or(Duration::from_secs(if resp.status == 429 {
                                20 * u64::from(attempt)
                            } else {
                                1 << attempt
                            }));
                    if wait > MAX_WAIT {
                        return Ok(resp);
                    }
                    if self.verbose {
                        eprintln!(
                            "Awin answered {}; trying again in {}s",
                            resp.status,
                            wait.as_secs()
                        );
                    }
                    (self.sleep)(wait);
                }
                _ => return Ok(resp),
            }
        }
    }

    /// The JSON of a GET.
    pub fn get(&self, path: &str, query: &[(&str, String)]) -> Result<Value, CliError> {
        let url = self.url(path);
        let resp = self.send(|| HttpRequest::get(url.clone()).query(query))?;
        json_body(&resp)
    }

    /// The JSON of a POST with a JSON body.
    pub fn post_json(
        &self,
        path: &str,
        query: &[(&str, String)],
        body: &Value,
    ) -> Result<Value, CliError> {
        let url = self.url(path);
        let text = body.to_string();
        let resp = self.send(|| {
            HttpRequest::new("POST", url.clone())
                .query(query)
                .header("Content-Type", "application/json")
                .body(text.clone())
        })?;
        json_body(&resp)
    }
}

/// A successful answer's JSON. An empty body is `null`.
pub fn json_body(resp: &HttpResponse) -> Result<Value, CliError> {
    if resp.body.trim().is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_str(&resp.body).map_err(|_| {
        CliError::Upstream(format!(
            "Awin answered {} with a body that is not JSON",
            resp.status
        ))
    })
}

/// Control characters dropped and the length bounded: Awin's words, printed
/// after ours.
pub fn printable(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(max).collect()
}

#[cfg(test)]
fn awin_says(v: &Value) -> String {
    let (code, message) = awin_code_and_message(v);
    awin_text(v, code, message)
}

/// The code and the message of an error body, from whichever of Awin's
/// shapes it has. Awin's newer APIs answer RFC 9457 problem details
/// (`{"title", "detail", "code"}`); the legacy ones under api.awin.com
/// document no shape and answer `{"error", "description"}`, so
/// `{"code", "message"}` and `{"error": {"code", "message"}}` are read too.
fn awin_code_and_message(v: &Value) -> (Option<String>, Option<String>) {
    let pick = |v: &Value, keys: &[&str]| -> Option<String> {
        keys.iter().find_map(|k| match &v[*k] {
            Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        })
    };
    let nested = &v["error"];
    let code = pick(v, &["error", "code"])
        .or_else(|| pick(nested, &["code"]))
        .or_else(|| pick(v, &["title"]));
    let message = pick(
        v,
        &[
            "detail",
            "description",
            "message",
            "error_description",
            "errorMessage",
        ],
    )
    .or_else(|| pick(nested, &["message", "description"]));
    (code, message)
}

fn awin_text(v: &Value, code: Option<String>, message: Option<String>) -> String {
    if code.is_none() && message.is_none() {
        // A body in no known shape, such as the link builder's
        // `{"status": 400, "destinationUrl": "deeplinkNotPermitted"}`: name
        // its text fields as they are.
        if let Value::Object(m) = v {
            let fields: Vec<String> = m
                .iter()
                .filter(|(k, _)| !["type", "instance", "status"].contains(&k.as_str()))
                .filter_map(|(k, x)| x.as_str().map(|s| format!("{k}: {}", printable(s, 100))))
                .take(4)
                .collect();
            return fields.join(", ");
        }
    }
    [code, message]
        .into_iter()
        .flatten()
        .map(|s| printable(&s, 200))
        .collect::<Vec<_>>()
        .join(": ")
}

/// An error answer, mapped onto the family's exit codes.
pub fn api_error(resp: &HttpResponse) -> CliError {
    let v: Value = serde_json::from_str(&resp.body).unwrap_or(Value::Null);
    let (code, message) = awin_code_and_message(&v);
    let missing_relationship = code.as_deref() == Some(MISSING_RELATIONSHIP);
    let said = awin_text(&v, code, message);
    let status = resp.status;
    let what = if said.is_empty() {
        format!("Awin answered {status}")
    } else {
        format!("Awin answered {status} ({said})")
    };
    if missing_relationship {
        // Awin answers this with a 401 (commission groups) or a 404
        // (programme details): the token is fine, the programme is not
        // joined.
        return CliError::NotFound(what).with_remedy(format!(
            "this publisher has no such relationship with the advertiser: `{BIN} programme <ID>` \
             shows the membership, and commission groups come once the programme is joined"
        ));
    }
    let e = match status {
        401 => CliError::Auth(what)
            .because(Reason::CredentialRefused)
            .with_remedy(login_remedy()),
        403 => CliError::Auth(what)
            .because(Reason::Forbidden)
            .with_remedy(format!(
                "the token cannot read this: check the publisher id (`{BIN} accounts`) and \
                 that the programme is joined"
            )),
        404 => CliError::NotFound(what),
        400 | 422 => CliError::Upstream(what).because(Reason::BadRequest),
        _ => CliError::Upstream(what),
    };
    if status == 429 || status >= 500 {
        if let Some(w) = resp.retry_after(crate::now() as i64) {
            return e.with_remedy(format!("try again in {}s", w.as_secs()));
        }
        if status == 429 {
            return e.with_remedy("Awin allows about 20 requests a minute; try again in a minute");
        }
    }
    e
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// Answers each request with the next canned response and records what
    /// was sent.
    struct Canned {
        answers: RefCell<Vec<HttpResponse>>,
        sent: RefCell<Vec<HttpRequest>>,
    }

    impl Canned {
        fn new(answers: Vec<HttpResponse>) -> Self {
            Canned {
                answers: RefCell::new(answers.into_iter().rev().collect()),
                sent: RefCell::new(Vec::new()),
            }
        }
    }

    impl Transport for Canned {
        async fn send(&self, request: HttpRequest) -> Result<HttpResponse, CliError> {
            self.sent.borrow_mut().push(request);
            Ok(self
                .answers
                .borrow_mut()
                .pop()
                .expect("a canned answer for every request"))
        }
    }

    fn client(t: &Canned) -> Client<'_, Canned> {
        let mut c = Client::new(t, "https://api.example", Secret::new("synthetic-token"));
        c.sleep = |_| {};
        c
    }

    #[test]
    fn no_relationship_is_not_a_refused_token() {
        for status in [401, 404] {
            let resp = HttpResponse::new(
                status,
                r#"{"error":"missing.relationship","description":"No relationship exists"}"#,
            );
            let e = api_error(&resp);
            assert_eq!(e.exit_code(), 4, "{status}");
            assert!(e
                .to_string()
                .contains("missing.relationship: No relationship exists"));
            assert!(e.remedy().unwrap().contains("programme"));
        }
        let e = api_error(&HttpResponse::new(
            401,
            r#"{"error":"invalid_token","description":"Invalid access token"}"#,
        ));
        assert_eq!(e.exit_code(), 3);
    }

    #[test]
    fn an_unknown_error_shape_still_says_what_it_holds() {
        let v = serde_json::json!({"status": 400, "destinationUrl": "deeplinkNotPermitted"});
        assert_eq!(awin_says(&v), "destinationUrl: deeplinkNotPermitted");
        let v =
            serde_json::json!({"error": "invalid_token", "description": "Invalid access token"});
        assert_eq!(awin_says(&v), "invalid_token: Invalid access token");
    }

    #[test]
    fn the_token_goes_as_a_bearer_header() {
        let t = Canned::new(vec![HttpResponse::new(200, "[]")]);
        let v = client(&t)
            .get("/accounts", &[("type", "publisher".into())])
            .unwrap();
        assert_eq!(v, serde_json::json!([]));
        let sent = t.sent.borrow();
        assert_eq!(sent[0].url, "https://api.example/accounts?type=publisher");
        assert_eq!(
            sent[0].header_value("Authorization"),
            Some("Bearer synthetic-token")
        );
        assert!(!sent[0].url.contains("synthetic-token"));
    }

    #[test]
    fn a_429_is_retried_and_then_given_up() {
        let t = Canned::new(vec![
            HttpResponse::new(429, "").header("Retry-After", "2"),
            HttpResponse::new(200, "{\"ok\":true}"),
        ]);
        assert_eq!(client(&t).get("/x", &[]).unwrap()["ok"], true);
        assert_eq!(t.sent.borrow().len(), 2);

        let t = Canned::new(vec![
            HttpResponse::new(503, ""),
            HttpResponse::new(503, ""),
            HttpResponse::new(503, ""),
        ]);
        assert_eq!(client(&t).get("/x", &[]).unwrap_err().exit_code(), 5);
        assert_eq!(t.sent.borrow().len(), 3);

        let t = Canned::new(vec![
            HttpResponse::new(429, "").header("Retry-After", "3600")
        ]);
        let e = client(&t).get("/x", &[]).unwrap_err();
        assert_eq!(e.exit_code(), 5);
        assert_eq!(t.sent.borrow().len(), 1, "an hour's wait is not waited");
    }

    #[test]
    fn a_request_keeps_its_own_accept_and_others_ask_for_json() {
        let t = Canned::new(vec![
            HttpResponse::new(200, "x"),
            HttpResponse::new(200, "{}"),
        ]);
        let c = client(&t);
        c.send(|| HttpRequest::get("https://api.example/feed.jsonl").header("Accept", "*/*"))
            .unwrap();
        c.get("/x", &[]).unwrap();
        let accepts: Vec<Vec<String>> = t
            .sent
            .borrow()
            .iter()
            .map(|r| {
                r.headers
                    .iter()
                    .filter(|(n, _)| n.eq_ignore_ascii_case("accept"))
                    .map(|(_, v)| v.clone())
                    .collect()
            })
            .collect();
        assert_eq!(
            accepts,
            vec![
                vec!["*/*".to_string()],
                vec!["application/json".to_string()]
            ]
        );
    }

    #[test]
    fn errors_map_onto_exit_codes() {
        let e = api_error(&HttpResponse::new(
            401,
            r#"{"error":"invalid_token","description":"The token is invalid"}"#,
        ));
        assert_eq!(e.exit_code(), 3);
        assert!(
            e.message().contains("invalid_token: The token is invalid"),
            "{}",
            e.message()
        );
        assert_eq!(api_error(&HttpResponse::new(403, "")).exit_code(), 3);
        assert_eq!(api_error(&HttpResponse::new(404, "")).exit_code(), 4);
        let e = api_error(&HttpResponse::new(
            400,
            r#"{"code":400,"message":"bad date"}"#,
        ));
        assert_eq!(e.exit_code(), 5);
        assert_eq!(e.reason(), Some(Reason::BadRequest));
        assert!(e.message().contains("bad date"));
        assert_eq!(api_error(&HttpResponse::new(500, "<html>")).exit_code(), 5);
        let e = api_error(&HttpResponse::new(429, ""));
        assert!(e.remedy().unwrap().contains("minute"));
    }

    #[test]
    fn a_body_that_is_not_json_is_an_upstream_error() {
        assert_eq!(
            json_body(&HttpResponse::new(200, "<html>"))
                .unwrap_err()
                .exit_code(),
            5
        );
        assert_eq!(json_body(&HttpResponse::new(204, "")).unwrap(), Value::Null);
    }
}
