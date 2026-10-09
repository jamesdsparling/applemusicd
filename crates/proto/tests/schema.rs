use std::path::PathBuf;

use applemusicd_proto::schema::protocol_schema_string;

#[test]
fn committed_schema_is_current() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/protocol.json");
    let generated = protocol_schema_string();
    if std::env::var_os("UPDATE_SCHEMA").is_some() {
        std::fs::write(&path, &generated).unwrap();
        return;
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        committed == generated,
        "schema/protocol.json is stale; run `UPDATE_SCHEMA=1 cargo test -p applemusicd-proto`"
    );
}
