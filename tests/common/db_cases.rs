use crate::common::db::{Scope, TARGET_ERROR, options};
use migration::Migrator;

#[tokio::test]
async fn wrong_local_target_never_opens_a_socket() {
    let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    socket.set_nonblocking(true).unwrap();
    let uri = format!(
        "postgres://miniapp_hub_test_runner:synthetic-r0@{}/wrong_local_db",
        socket.local_addr().unwrap()
    );
    let result = Scope::run_target::<Migrator, ()>(options(Some(&uri), false), async |_| {
        panic!("错目标不得运行用例");
    })
    .await;
    assert_eq!(result.unwrap_err().to_string(), TARGET_ERROR);
    assert!(
        matches!(socket.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock)
    );
}

#[test]
fn rejects_ambiguous_or_unapproved_targets_without_connection() {
    const SAFE: &str =
        "postgres://miniapp_hub_test_runner:synthetic-r0@127.0.0.1:9/miniapp_hub_test";
    assert!(options(Some(SAFE), false).is_ok());
    assert!(options(Some(&SAFE.replace("127.0.0.1", "[::1]")), false).is_ok());
    assert!(options(Some(SAFE), true).is_err());
    assert!(options(None, false).is_err());
    for candidate in [
        String::new(),
        SAFE.replace("127.0.0.1", "localhost"),
        SAFE.replace("127.0.0.1", "%2Ftmp"),
        SAFE.replace(":9", ""),
        SAFE.replace("runner:", "wrong:"),
        SAFE.replace(":synthetic-r0", ""),
        SAFE.replace("/miniapp_hub_test", "/wrong_local_db"),
        format!("{SAFE}?options=-csearch_path=public"),
        format!("{SAFE}?hostaddr=127.0.0.1"),
        format!("{SAFE}#fragment"),
    ] {
        let err = options(Some(&candidate), false).expect_err("错目标被接受");
        assert!(!err.to_string().contains("synthetic-r0"));
    }
}
