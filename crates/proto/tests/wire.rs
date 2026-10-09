use applemusicd_proto::rpc::{Incoming, Request};
use applemusicd_proto::{methods, notifications, *};
use serde_json::{Value, json};

fn to_value<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap()
}

#[test]
fn request_envelope() {
    let req = Request::new::<methods::QueueAdd>(
        7,
        AddParams {
            uris: vec!["am:song:1".into()],
            at: None,
        },
    );
    assert_eq!(
        to_value(&req),
        json!({"jsonrpc": "2.0", "id": 7, "method": "queue.add", "params": {"uris": ["am:song:1"]}})
    );
    let req = Request::new::<methods::Ping>(1, Empty {});
    assert_eq!(to_value(&req)["params"], json!({}));
}

#[test]
fn insert_points() {
    assert_eq!(to_value(&InsertAt::NEXT), json!("next"));
    assert_eq!(to_value(&InsertAt::END), json!("end"));
    assert_eq!(to_value(&InsertAt::Index(3)), json!(3));
    let back: InsertAt = serde_json::from_value(json!("next")).unwrap();
    assert_eq!(back, InsertAt::NEXT);
    assert!(serde_json::from_value::<InsertAt>(json!("later")).is_err());
}

#[test]
fn seek_params_are_untagged() {
    assert_eq!(
        to_value(&SeekParams::Absolute { position_ms: 5000 }),
        json!({"position_ms": 5000})
    );
    assert_eq!(
        to_value(&SeekParams::Relative { offset_ms: -3000 }),
        json!({"offset_ms": -3000})
    );
    let back: SeekParams = serde_json::from_value(json!({"offset_ms": 10})).unwrap();
    assert_eq!(back, SeekParams::Relative { offset_ms: 10 });
}

#[test]
fn enums_are_snake_case() {
    assert_eq!(to_value(&PlaybackState::Playing), json!("playing"));
    assert_eq!(to_value(&Topic::Queue), json!("queue"));
}

#[test]
fn parse_response_and_error() {
    let ok = Incoming::parse(r#"{"jsonrpc":"2.0","id":3,"result":{"version":2}}"#).unwrap();
    assert_eq!(
        ok,
        Incoming::Response {
            id: 3,
            result: Ok(json!({"version": 2}))
        }
    );
    let err = Incoming::parse(
        r#"{"jsonrpc":"2.0","id":4,"error":{"code":-32001,"message":"no such item"}}"#,
    )
    .unwrap();
    match err {
        Incoming::Response {
            id: 4,
            result: Err(e),
        } => assert_eq!(e.code, error_codes::NOT_FOUND),
        other => panic!("{other:?}"),
    }
}

#[test]
fn parse_notification() {
    let n = Incoming::parse(r#"{"jsonrpc":"2.0","method":"queue.changed","params":{"version":9}}"#)
        .unwrap();
    assert_eq!(
        n.notification::<notifications::QueueChanged>()
            .unwrap()
            .unwrap(),
        QueueVersion { version: 9 }
    );
    assert!(n.notification::<notifications::PlayerChanged>().is_none());
}

#[test]
fn rejects_malformed() {
    assert!(Incoming::parse("{}").is_err());
    assert!(Incoming::parse(r#"{"jsonrpc":"1.0","id":1,"result":1}"#).is_err());
    assert!(Incoming::parse("not json").is_err());
}

#[test]
fn position_interpolation() {
    let s = PlayerStatus {
        state: PlaybackState::Playing,
        current_id: Some(1),
        position_ms: 1000,
        duration_ms: Some(5000),
        updated_at: 10_000,
        rate: 1.0,
        volume: 100,
        error: None,
        current: None,
        repeat: RepeatMode::Off,
        shuffle: false,
    };
    assert_eq!(s.position_at(12_000), 3000);
    assert_eq!(s.position_at(99_000), 5000);
    assert_eq!(PlayerStatus { rate: 0.0, ..s }.position_at(12_000), 1000);
}
