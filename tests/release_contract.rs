#[allow(dead_code)]
mod mock_ssh;
#[path = "support/release.rs"]
mod release;

#[tokio::test]
async fn config() {
    release::run_case("config").await.unwrap();
}

#[tokio::test]
async fn deadlines() {
    release::run_case("deadlines").await.unwrap();
}

#[tokio::test]
async fn startup() {
    release::run_case("startup").await.unwrap();
}

#[tokio::test]
async fn capture() {
    release::run_case("capture").await.unwrap();
}

#[tokio::test]
async fn strict() {
    release::run_case("strict").await.unwrap();
}

#[tokio::test]
async fn canonical() {
    release::run_case("canonical").await.unwrap();
}

#[tokio::test]
async fn reconnect() {
    release::run_case("reconnect").await.unwrap();
}
