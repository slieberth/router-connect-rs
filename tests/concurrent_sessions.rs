#[allow(dead_code)]
mod mock_ssh;
#[path = "support/concurrency.rs"]
mod concurrency;

#[tokio::test]
async fn session_results_follow_input_and_commands_are_sequential() {
    concurrency::run_case("ordered results").await.unwrap();
}
#[tokio::test]
async fn active_sessions_overlap_but_queue_does_not_start_on_cancel() {
    concurrency::run_case("bounded cancellation").await.unwrap();
}
#[tokio::test]
async fn independent_failures_do_not_stop_healthy_jobs() {
    concurrency::run_case("failure isolation").await.unwrap();
}
#[tokio::test]
async fn overall_deadline_preserves_completed_commands() {
    concurrency::run_case("session deadline").await.unwrap();
}
#[tokio::test]
async fn queue_time_is_not_charged_to_session_budget() {
    concurrency::run_case("queued budget").await.unwrap();
}
#[tokio::test]
async fn concurrent_jump_and_pager_remain_isolated() {
    concurrency::run_case("jump and pager").await.unwrap();
}
#[tokio::test]
async fn invalid_and_cancelled_jobs_do_not_connect() {
    concurrency::run_case("validation and pre-cancel").await.unwrap();
}
