//! An Awin on 127.0.0.1 that answers as docs/api.md says the real one does:
//! accounts, programmes and their details, commission groups, transactions,
//! the advertiser report, the link builder and its quota, offers, and the
//! Enhanced feed download. Invented throughout: the answers are
//! `tests/fixtures/awin`.

#![allow(dead_code)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use serde_json::Value;

/// The token the stub accepts.
pub const TOKEN: &str = "synthetic-token";
/// The publisher the fixtures belong to.
pub const PUBLISHER: &str = "1000001";

pub fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/awin/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

#[derive(Default)]
pub struct State {
    /// Every request: method, path, query and body.
    pub requests: Vec<Req>,
    /// `GET /accounts` answers two publisher accounts.
    pub two_publishers: bool,
    /// The next request answers 429 with `Retry-After: 0`.
    pub throttle_once: bool,
}

pub struct Stub {
    pub root: String,
    pub state: Arc<Mutex<State>>,
}

impl Stub {
    pub fn start() -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let root = format!("http://127.0.0.1:{port}");
        let state = Arc::new(Mutex::new(State::default()));
        let shared = state.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                handle(stream, &shared);
            }
        });
        Stub { root, state }
    }

    pub fn requests(&self) -> Vec<Req> {
        self.state.lock().unwrap().requests.clone()
    }

    /// The requests to paths ending in `suffix`.
    pub fn to(&self, suffix: &str) -> Vec<Req> {
        self.requests()
            .into_iter()
            .filter(|r| r.path.ends_with(suffix))
            .collect()
    }
}

#[derive(Clone, Debug)]
pub struct Req {
    pub method: String,
    pub path: String,
    pub query: Vec<(String, String)>,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Req {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn q(&self, name: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

pub fn decode(s: &str) -> String {
    let s = s.replace('+', " ");
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Days since 1970-01-01 of a `YYYY-MM-DD` date (Hinnant's days_from_civil).
pub fn day(date: &str) -> i64 {
    let p: Vec<i64> = date.split('-').map(|x| x.parse().unwrap()).collect();
    let (y, m, d) = (p[0] - i64::from(p[1] <= 2), p[1], p[2]);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn read_req(stream: &mut TcpStream) -> Option<Req> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    let mut headers = Vec::new();
    loop {
        let mut h = String::new();
        reader.read_line(&mut h).ok()?;
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((n, v)) = h.split_once(':') {
            headers.push((n.trim().to_string(), v.trim().to_string()));
        }
    }
    let len: usize = headers
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.parse().ok())
        .unwrap_or(0);
    let mut body = vec![0; len];
    reader.read_exact(&mut body).ok()?;
    let (path, qs) = target.split_once('?').unwrap_or((&target, ""));
    let query = qs
        .split('&')
        .filter_map(|p| p.split_once('='))
        .map(|(n, v)| (n.to_string(), decode(v)))
        .collect();
    Some(Req {
        method,
        path: path.to_string(),
        query,
        headers,
        body,
    })
}

struct Answer {
    status: u16,
    body: String,
    headers: Vec<(&'static str, String)>,
}

fn answer(status: u16, body: impl Into<String>) -> Answer {
    Answer {
        status,
        body: body.into(),
        headers: Vec::new(),
    }
}

fn handle(mut stream: TcpStream, state: &Arc<Mutex<State>>) {
    let Some(req) = read_req(&mut stream) else {
        return;
    };
    state.lock().unwrap().requests.push(req.clone());
    let a = route(&req, state);
    let mut head = format!(
        "HTTP/1.1 {} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        a.status,
        a.body.len()
    );
    for (n, v) in &a.headers {
        head.push_str(&format!("{n}: {v}\r\n"));
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(a.body.as_bytes());
}

fn route(req: &Req, state: &Arc<Mutex<State>>) -> Answer {
    {
        let mut s = state.lock().unwrap();
        if s.throttle_once {
            s.throttle_once = false;
            let mut a = answer(429, "");
            a.headers.push(("Retry-After", "0".into()));
            return a;
        }
    }
    if req.header("Authorization") != Some(&format!("Bearer {TOKEN}")) {
        return answer(401, fixture("error-unauthorized.json"));
    }
    if req.query.iter().any(|(n, _)| n == "accessToken") {
        return answer(400, r#"{"error":"the token belongs in the header"}"#);
    }
    let p = req.path.as_str();
    if p == "/accounts" {
        let two = state.lock().unwrap().two_publishers;
        return answer(
            200,
            fixture(if two {
                "accounts-two-publishers.json"
            } else {
                "accounts.json"
            }),
        );
    }
    let (Some(rest), plural) = (
        p.strip_prefix("/publishers/")
            .or_else(|| p.strip_prefix("/publisher/")),
        p.starts_with("/publishers/"),
    ) else {
        return answer(404, "");
    };
    let (publisher, endpoint) = rest.split_once('/').unwrap_or((rest, ""));
    if publisher != PUBLISHER {
        return answer(
            403,
            r#"{"title":"Forbidden","status":403,"detail":"No access to this account","code":"FORBIDDEN"}"#,
        );
    }
    let adv = req.q("advertiserId").unwrap_or("");
    match (req.method.as_str(), endpoint, plural) {
        ("GET", "programmes", true) => answer(200, fixture("programmes-joined.json")),
        ("GET", "programmedetails", true) => match adv {
            "2000001" => answer(200, fixture("programme-details.json")),
            "2000002" => answer(200, fixture("programme-details-notjoined.json")),
            "2000003" => answer(200, fixture("programme-details-pending.json")),
            _ => answer(404, fixture("error-missing-relationship.json")),
        },
        // Awin answers a programme not joined with a 401 here, not a 403.
        ("GET", "commissiongroups", true) => match adv {
            "2000001" => answer(200, fixture("commission-groups.json")),
            _ => answer(401, fixture("error-missing-relationship.json")),
        },
        ("GET", "transactions/", true) => {
            let start = req.q("startDate").unwrap_or("");
            let end = req.q("endDate").unwrap_or("");
            if start.len() != 19 || end.len() != 19 {
                return answer(
                    400,
                    format!(
                        r#"{{"error":"type.mismatch","description":"Wrong data type for parameter '{}'"}}"#,
                        if start.len() != 19 {
                            "startDate"
                        } else {
                            "endDate"
                        }
                    ),
                );
            }
            // Awin counts the dates' days apart, not the hours.
            if day(&end[..10]) - day(&start[..10]) > 31 {
                return answer(400, fixture("error-range.json"));
            }
            if start.starts_with("2026-01") {
                answer(200, fixture("transactions-january.json"))
            } else if start.starts_with("2026-02") {
                answer(200, fixture("transactions-february.json"))
            } else {
                answer(200, "[]")
            }
        }
        ("GET", "reports/advertiser", true) => answer(200, fixture("report-advertiser.json")),
        ("POST", "linkbuilder/generate", true) => {
            let body = req.json();
            match body["advertiserId"].as_u64() {
                Some(2000001) if body["shorten"] == true => {
                    answer(200, fixture("link-shortened.json"))
                }
                Some(2000001) => answer(200, fixture("link.json")),
                // An advertiser that takes no deep links: its default page only.
                Some(2000003) if body.get("destinationUrl").is_some() => {
                    answer(400, fixture("link-deeplink-not-permitted.json"))
                }
                Some(2000003) => answer(200, fixture("link.json")),
                _ => answer(200, fixture("link-refused.json")),
            }
        }
        ("GET", "linkbuilder/quota", true) => answer(200, fixture("link-quota.json")),
        ("POST", "promotions", false) => answer(200, fixture("offers-page-1.json")),
        ("GET", e, true)
            if e.starts_with("awinfeeds/download/")
                && req
                    .header("Accept")
                    .is_some_and(|a| a.contains("application/json")) =>
        {
            answer(
                406,
                r#"{"error":"exception","description":"Not Acceptable (406 NOT_ACCEPTABLE)"}"#,
            )
        }
        ("GET", e, true) if e.starts_with("awinfeeds/download/") => {
            match e.trim_start_matches("awinfeeds/download/") {
                "2000001-retail-en_US.jsonl" => answer(200, fixture("feed-en_US.jsonl")),
                "2000001-retail-en_GB.jsonl" => answer(200, fixture("feed-en_GB-incomplete.jsonl")),
                _ => answer(404, fixture("feed-not-found.json")),
            }
        }
        _ => answer(404, ""),
    }
}
