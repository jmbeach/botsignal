//! Who may open `GET /events`, on which addresses, and from which web pages.

mod event_stream_support;

use event_stream_support::{API_KEY, EventStream, serve, serve_on, state_with};
use reqwest::{Client, Method};

// @spec STREAM-032, AUTH-012
#[tokio::test]
async fn a_valid_key_opens_an_event_stream() {
    let base = serve(state_with([])).await;
    let response = Client::new()
        .get(format!("{base}/events"))
        .bearer_auth(API_KEY)
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()["content-type"], "text/event-stream");
    EventStream::new(response).snapshot().await;
}

// Pins the Bearer middleware as what admits a client (AUTH-012).
// @spec STREAM-034, AUTH-012
#[tokio::test]
async fn the_key_is_accepted_only_in_the_authorization_header() {
    let base = serve(state_with([])).await;
    let client = Client::new();
    let events = format!("{base}/events");
    let refused = [
        (
            "no key",
            client.get(&events),
            "missing authorization header",
        ),
        (
            "key in the URL",
            client.get(format!(
                "{events}?token={API_KEY}&api_key={API_KEY}&access_token={API_KEY}"
            )),
            "missing authorization header",
        ),
        (
            "key in a cookie",
            client.get(&events).header(
                "Cookie",
                format!("token={API_KEY}; api_key={API_KEY}; Authorization=Bearer {API_KEY}"),
            ),
            "missing authorization header",
        ),
        (
            "wrong key",
            client.get(&events).bearer_auth("wrong"),
            "invalid api key",
        ),
    ];
    for (case, request, error) in refused {
        let response = request.send().await.unwrap();
        assert_eq!(response.status(), 401, "{case}");
        let body: serde_json::Value = response.json().await.unwrap();
        assert_eq!(body["error"], error, "{case}");
    }
}

// @spec STREAM-033
#[tokio::test]
async fn the_stream_is_served_on_every_bind_address() {
    for (bind, reach) in [
        ("127.0.0.1:0", "127.0.0.1"),
        ("[::1]:0", "[::1]"),
        ("0.0.0.0:0", "127.0.0.1"),
    ] {
        let addr = serve_on(state_with([]), bind).await;
        let mut stream = EventStream::open(&format!("http://{reach}:{}", addr.port())).await;
        stream.snapshot().await;
    }
}

const LOCAL_PAGES: [&str; 2] = ["http://localhost:5173", "http://127.0.0.1:8080"];

/// One request per kind of response: a stream, an answer, a refusal by the key
/// check, and an unknown path.
fn requests(base: &str) -> Vec<(reqwest::RequestBuilder, u16)> {
    let client = Client::new();
    vec![
        (
            client.get(format!("{base}/events")).bearer_auth(API_KEY),
            200,
        ),
        (
            client.get(format!("{base}/status")).bearer_auth(API_KEY),
            200,
        ),
        (client.get(format!("{base}/events")), 401),
        (
            client.get(format!("{base}/nowhere")).bearer_auth(API_KEY),
            404,
        ),
    ]
}

// @spec STREAM-041
#[tokio::test]
async fn local_pages_may_read_every_response() {
    let base = serve(state_with([])).await;
    for origin in LOCAL_PAGES {
        for (request, status) in requests(&base) {
            let response = request.header("Origin", origin).send().await.unwrap();
            assert_eq!(response.status(), status);
            assert_eq!(
                response.headers()["access-control-allow-origin"],
                origin,
                "status {status}"
            );
        }
    }
}

// @spec STREAM-042
#[tokio::test]
async fn other_pages_may_read_no_response() {
    let base = serve(state_with([])).await;
    for origin in [
        "http://localhost",
        "http://127.0.0.1",
        "https://localhost:5173",
        "http://localhost.example.com:5173",
        "https://example.com",
        "null",
    ] {
        for (request, _) in requests(&base) {
            let response = request.header("Origin", origin).send().await.unwrap();
            assert!(
                !response
                    .headers()
                    .contains_key("access-control-allow-origin"),
                "{origin}"
            );
        }
    }
}

// @spec STREAM-044
#[tokio::test]
async fn a_preflight_needs_no_key_and_names_the_headers_asked_for() {
    let base = serve(state_with([])).await;
    for path in ["/events", "/status"] {
        let response = Client::new()
            .request(Method::OPTIONS, format!("{base}{path}"))
            .header("Origin", LOCAL_PAGES[0])
            .header("Access-Control-Request-Method", "GET")
            .header("Access-Control-Request-Headers", "authorization,x-custom")
            .send()
            .await
            .unwrap();

        assert_eq!(response.status(), 200, "{path}");
        let allowed = response.headers()["access-control-allow-headers"]
            .to_str()
            .unwrap()
            .to_lowercase();
        let allowed: Vec<&str> = allowed.split(',').map(str::trim).collect();
        assert_eq!(allowed, ["authorization", "x-custom"], "{path}");
    }
}
