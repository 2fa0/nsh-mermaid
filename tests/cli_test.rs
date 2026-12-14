#![cfg(feature = "cli")]

use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn worker_replies_to_invalid_utf8_without_dropping_later_requests() {
    let mut worker = Command::new(env!("CARGO_BIN_EXE_nsh-mermaid-cli"))
        .arg("--worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = worker.stdin.take().unwrap();
    stdin.write_all(b"{\"id\":1,\"code\":\"graph LR; A-->B\"}\n\xff\n{\"id\":2,\"code\":\"graph LR; A-->B\"}\n").unwrap();
    drop(stdin);

    let output = worker.wait_with_output().unwrap();
    assert!(output.status.success());
    let replies = String::from_utf8(output.stdout).unwrap();
    let replies: Vec<serde_json::Value> = replies
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(replies.len(), 3);
    assert_eq!(replies[0]["id"], 1);
    assert_eq!(replies[0]["ok"], true);
    assert_eq!(replies[1]["ok"], false);
    assert!(
        replies[1]["error"]
            .as_str()
            .unwrap()
            .contains("Invalid JSON request")
    );
    assert_eq!(replies[2]["id"], 2);
    assert_eq!(replies[2]["ok"], true);
}
