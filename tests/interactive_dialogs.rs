#[allow(dead_code)]
mod mock_ssh;
#[path = "support/dialog.rs"]
mod dialog;

#[tokio::test]
async fn sequence() {
    dialog::run_case("sequence").await.unwrap();
}

#[tokio::test]
async fn public() {
    dialog::run_case("public").await.unwrap();
}

#[tokio::test]
async fn repeat() {
    dialog::run_case("repeat").await.unwrap();
}

#[tokio::test]
async fn wrong_order() {
    dialog::run_case("wrong order").await.unwrap();
}

#[tokio::test]
async fn echo_gate() {
    dialog::run_case("echo gate").await.unwrap();
}

#[tokio::test]
async fn missing_step() {
    dialog::run_case("missing step").await.unwrap();
}

#[tokio::test]
async fn unknown_deadline() {
    dialog::run_case("unknown deadline").await.unwrap();
}

#[tokio::test]
async fn jump() {
    dialog::run_case("jump").await.unwrap();
}

#[tokio::test]
async fn invalid() {
    dialog::run_case("invalid").await.unwrap();
}

#[tokio::test]
async fn jump_failure() {
    dialog::run_case("jump failure").await.unwrap();
}

#[tokio::test]
async fn cancel() {
    dialog::run_case("cancel").await.unwrap();
}
