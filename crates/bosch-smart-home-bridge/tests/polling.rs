//! Long polling (JSON-RPC on /remote/json-rpc) against a local mock controller.

mod support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bosch_smart_home_bridge::{BshcClient, Error, LongPollConfig, PollItem};
use futures_util::StreamExt as _;
use serde_json::{Value, json};
use support::{ClientAuth, MockShc, Pki, Recorded, Reply, client_for, test_certificate};

async fn setup(
    reply: impl Fn(&Recorded) -> Reply + Send + Sync + 'static,
) -> (MockShc, BshcClient) {
    let pki = Pki::new();
    let mock = MockShc::start(&pki, ClientAuth::Required, reply).await;
    let client = client_for(&mock, &pki, &test_certificate());
    (mock, client)
}

fn rpc_method(request: &Recorded) -> String {
    request.json()["method"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

fn rpc_result(result: Value) -> Reply {
    let mut response = serde_json::Map::new();
    response.insert("result".to_owned(), result);
    response.insert("jsonrpc".to_owned(), json!("2.0"));
    Reply::json(Value::Object(response))
}

fn rpc_error(code: i64, message: &str) -> Reply {
    Reply::json(json!({"error": {"code": code, "message": message}, "jsonrpc": "2.0"}))
}

fn event(n: u32) -> Value {
    json!({"@type": "DeviceServiceData", "id": "TemperatureLevel", "deviceId": "hdm:ZigBee:0011", "state": {"temperature": n}})
}

fn fast() -> LongPollConfig {
    LongPollConfig {
        poll_timeout: Duration::from_secs(1),
        grace: Duration::from_secs(2),
        initial_backoff: Duration::from_millis(20),
        max_backoff: Duration::from_millis(100),
    }
}

fn polls(mock: &MockShc) -> Vec<Value> {
    mock.requests()
        .iter()
        .filter(|r| rpc_method(r) == "RE/longPoll")
        .map(|r| r.json()["params"].clone())
        .collect()
}

#[tokio::test]
async fn low_level_calls_send_json_rpc() {
    let (mock, client) = setup(|r| match rpc_method(r).as_str() {
        "RE/subscribe" => rpc_result(json!("poll-1")),
        "RE/longPoll" => rpc_result(json!([event(1)])),
        _ => rpc_result(Value::Null),
    })
    .await;

    let poll_id = client.subscribe().await.unwrap();
    let events = client
        .long_poll(&poll_id, Duration::from_secs(30))
        .await
        .unwrap();
    client.unsubscribe(&poll_id).await.unwrap();

    assert_eq!(poll_id, "poll-1");
    assert_eq!(events, vec![event(1)]);
    let bodies: Vec<_> = mock.requests().iter().map(Recorded::json).collect();
    assert_eq!(
        bodies,
        vec![
            json!({"jsonrpc": "2.0", "method": "RE/subscribe", "params": ["com/bosch/sh/remote/*", null]}),
            json!({"jsonrpc": "2.0", "method": "RE/longPoll", "params": ["poll-1", 30]}),
            json!({"jsonrpc": "2.0", "method": "RE/unsubscribe", "params": ["poll-1"]}),
        ]
    );
    assert!(
        mock.requests()
            .iter()
            .all(|r| r.method == "POST" && r.path == "/remote/json-rpc")
    );
}

#[tokio::test]
async fn accepts_batch_shaped_responses() {
    let (_mock, client) = setup(|r| match rpc_method(r).as_str() {
        "RE/subscribe" => Reply::json(json!([{"result": "poll-9", "jsonrpc": "2.0"}])),
        _ => Reply::json(json!([{"result": [event(2)], "jsonrpc": "2.0"}])),
    })
    .await;

    assert_eq!(client.subscribe().await.unwrap(), "poll-9");
    assert_eq!(
        client
            .long_poll("poll-9", Duration::from_secs(1))
            .await
            .unwrap(),
        vec![event(2)]
    );
}

#[tokio::test]
async fn json_rpc_errors_are_typed() {
    let (_mock, client) = setup(|_| rpc_error(-32001, "no subscription with id: x")).await;

    let err = client
        .long_poll("x", Duration::from_secs(1))
        .await
        .unwrap_err();

    assert!(
        matches!(err, Error::JsonRpc { code: -32001, .. }),
        "{err:?}"
    );
}

#[tokio::test]
async fn long_poll_waits_longer_than_regular_request_timeout() {
    let pki = Pki::new();
    let mock = MockShc::start(&pki, ClientAuth::Required, |_| {
        rpc_result(json!([])).delayed(Duration::from_millis(600))
    })
    .await;
    let client = BshcClient::builder("127.0.0.1")
        .client_certificate(test_certificate())
        .server_verification(pki.verification())
        .ports(mock.ports())
        .request_timeout(Duration::from_millis(100))
        .build()
        .unwrap();

    let events = client.long_poll("p", Duration::from_secs(1)).await.unwrap();

    assert!(events.is_empty());
}

#[tokio::test]
async fn stream_yields_events_and_resubscribes_when_poll_id_expires() {
    let state = Arc::new(Mutex::new(0u32));
    let polls_done = state.clone();
    let subscriptions = Arc::new(Mutex::new(0u32));
    let subs = subscriptions.clone();
    let (mock, client) = setup(move |r| match rpc_method(r).as_str() {
        "RE/subscribe" => {
            let mut n = subs.lock().unwrap();
            *n += 1;
            rpc_result(json!(format!("poll-{n}")))
        }
        "RE/longPoll" => {
            let mut n = polls_done.lock().unwrap();
            *n += 1;
            match *n {
                1 => rpc_result(json!([event(1), event(2)])),
                2 => rpc_result(json!([])),
                3 => rpc_error(-32001, "No subscription with id: poll-1"),
                4 => rpc_result(json!([event(3)])),
                _ => rpc_result(json!([])).delayed(Duration::from_millis(200)),
            }
        }
        _ => rpc_result(Value::Null),
    })
    .await;

    let items: Vec<PollItem> = client.events_with(fast()).take(6).collect().await;

    assert!(
        matches!(&items[0], PollItem::Subscribed { poll_id } if poll_id == "poll-1"),
        "{items:?}"
    );
    assert!(
        matches!(&items[1], PollItem::Event(e) if *e == event(1)),
        "{items:?}"
    );
    assert!(
        matches!(&items[2], PollItem::Event(e) if *e == event(2)),
        "{items:?}"
    );
    assert!(
        matches!(
            &items[3],
            PollItem::Error(Error::JsonRpc { code: -32001, .. })
        ),
        "{items:?}"
    );
    assert!(
        matches!(&items[4], PollItem::Subscribed { poll_id } if poll_id == "poll-2"),
        "{items:?}"
    );
    assert!(
        matches!(&items[5], PollItem::Event(e) if *e == event(3)),
        "{items:?}"
    );
    let params = polls(&mock);
    assert_eq!(params[0], json!(["poll-1", 1]));
    assert_eq!(params[3], json!(["poll-2", 1]));
}

#[tokio::test]
async fn transport_errors_back_off_and_keep_the_poll_id() {
    let polls_done = Arc::new(Mutex::new(0u32));
    let counter = polls_done.clone();
    let (mock, client) = setup(move |r| match rpc_method(r).as_str() {
        "RE/subscribe" => rpc_result(json!("poll-1")),
        "RE/longPoll" => {
            let mut n = counter.lock().unwrap();
            *n += 1;
            if *n <= 2 {
                Reply::status(503, "starting")
            } else {
                rpc_result(json!([event(7)]))
            }
        }
        _ => rpc_result(Value::Null),
    })
    .await;

    let items: Vec<PollItem> = client.events_with(fast()).take(4).collect().await;

    assert!(matches!(&items[0], PollItem::Subscribed { .. }));
    assert!(
        matches!(&items[1], PollItem::Error(e) if e.status() == Some(503)),
        "{items:?}"
    );
    assert!(
        matches!(&items[2], PollItem::Error(e) if e.status() == Some(503)),
        "{items:?}"
    );
    assert!(
        matches!(&items[3], PollItem::Event(e) if *e == event(7)),
        "{items:?}"
    );
    let subscribes = mock
        .requests()
        .iter()
        .filter(|r| rpc_method(r) == "RE/subscribe")
        .count();
    assert_eq!(subscribes, 1);
    assert!(polls(&mock).iter().all(|p| p[0] == "poll-1"));
}

#[tokio::test]
async fn resubscribes_at_once_after_an_outage_ends_with_an_expired_poll_id() {
    let polls_done = Arc::new(Mutex::new(0u32));
    let counter = polls_done.clone();
    let (_mock, client) = setup(move |r| match rpc_method(r).as_str() {
        "RE/subscribe" => rpc_result(json!("poll-1")),
        "RE/longPoll" => {
            let mut n = counter.lock().unwrap();
            *n += 1;
            match *n {
                1..=3 => Reply::empty(503),
                4 => rpc_error(-32001, "No subscription with id: poll-1"),
                _ => rpc_result(json!([])).delayed(Duration::from_millis(200)),
            }
        }
        _ => rpc_result(Value::Null),
    })
    .await;
    let config = LongPollConfig {
        initial_backoff: Duration::from_millis(100),
        max_backoff: Duration::from_secs(2),
        ..fast()
    };

    let mut stream = client.events_with(config);
    for _ in 0..4 {
        stream.next().await;
    }
    let expired = stream.next().await;
    let started = tokio::time::Instant::now();
    let resubscribed = stream.next().await;

    assert!(
        matches!(expired, Some(PollItem::Error(Error::JsonRpc { .. }))),
        "{expired:?}"
    );
    assert!(
        matches!(resubscribed, Some(PollItem::Subscribed { .. })),
        "{resubscribed:?}"
    );
    assert!(
        started.elapsed() < Duration::from_millis(300),
        "{:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn failed_subscribe_is_retried_with_backoff() {
    let attempts = Arc::new(Mutex::new(0u32));
    let counter = attempts.clone();
    let (_mock, client) = setup(move |r| match rpc_method(r).as_str() {
        "RE/subscribe" => {
            let mut n = counter.lock().unwrap();
            *n += 1;
            if *n == 1 {
                Reply::empty(500)
            } else {
                rpc_result(json!("poll-2"))
            }
        }
        _ => rpc_result(json!([])).delayed(Duration::from_millis(200)),
    })
    .await;

    let items: Vec<PollItem> = client.events_with(fast()).take(2).collect().await;

    assert!(
        matches!(&items[0], PollItem::Error(e) if e.status() == Some(500)),
        "{items:?}"
    );
    assert!(
        matches!(&items[1], PollItem::Subscribed { poll_id } if poll_id == "poll-2"),
        "{items:?}"
    );
}

#[tokio::test]
async fn dropping_the_stream_unsubscribes() {
    let (mock, client) = setup(|r| match rpc_method(r).as_str() {
        "RE/subscribe" => rpc_result(json!("poll-1")),
        "RE/longPoll" => rpc_result(json!([event(1)])).delayed(Duration::from_millis(50)),
        _ => rpc_result(Value::Null),
    })
    .await;

    let mut stream = client.events_with(fast());
    assert!(matches!(
        stream.next().await,
        Some(PollItem::Subscribed { .. })
    ));
    assert!(matches!(stream.next().await, Some(PollItem::Event(_))));
    drop(stream);

    let mut unsubscribed = false;
    for _ in 0..50 {
        if mock
            .requests()
            .iter()
            .any(|r| rpc_method(r) == "RE/unsubscribe")
        {
            unsubscribed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(unsubscribed, "no RE/unsubscribe after drop");
    let request = mock
        .requests()
        .into_iter()
        .find(|r| rpc_method(r) == "RE/unsubscribe")
        .unwrap();
    assert_eq!(request.json()["params"], json!(["poll-1"]));
}

#[tokio::test]
async fn close_unsubscribes_and_waits() {
    let (mock, client) = setup(|r| match rpc_method(r).as_str() {
        "RE/subscribe" => rpc_result(json!("poll-1")),
        "RE/longPoll" => rpc_result(json!([])).delayed(Duration::from_millis(50)),
        _ => rpc_result(Value::Null),
    })
    .await;

    let mut stream = client.events_with(fast());
    assert!(matches!(
        stream.next().await,
        Some(PollItem::Subscribed { .. })
    ));
    stream.close().await;

    assert!(
        mock.requests()
            .iter()
            .any(|r| rpc_method(r) == "RE/unsubscribe")
    );
}
