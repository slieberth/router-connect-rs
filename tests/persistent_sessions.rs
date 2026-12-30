#[allow(dead_code)]
mod mock_ssh;
#[path = "support/persistent.rs"]
mod persistent;

#[tokio::test]
async fn reusable_sessions_serialize_and_isolate_ptys() {
    persistent::run_case("reuse and serialization").await.unwrap();
}
#[tokio::test]
async fn capacity_idle_expiration_and_cleanup() {
    persistent::run_case("idle capacity").await.unwrap();
}
#[tokio::test]
async fn timeout_blocks_reuse_until_explicit_reconnect() {
    persistent::run_case("invalidation reconnect").await.unwrap();
}
#[tokio::test]
async fn unsolicited_data_blocks_reuse() {
    persistent::run_case("unsolicited data").await.unwrap();
}
#[tokio::test]
async fn persistent_nested_and_mode_contexts() {
    persistent::run_case("jump mode").await.unwrap();
}
#[tokio::test]
async fn persistent_pager_and_framed_device_rejection() {
    persistent::run_case("pager and rejection").await.unwrap();
}
