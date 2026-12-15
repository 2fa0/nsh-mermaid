//! The CLI's JSON/NDJSON modes and its file mode.

#![cfg(feature = "cli")]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// A per-test directory that cleans itself up.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("nsh-mermaid-cli-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temporary directory");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn write(&self, name: &str, contents: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, contents).expect("write input");
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_nsh-mermaid-cli"))
}

fn run(args: &[&str]) -> Output {
    cli()
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("run nsh-mermaid-cli")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn worker_replies_to_invalid_utf8_without_dropping_later_requests() {
    let mut worker = cli()
        .arg("--worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn worker");
    let mut stdin = worker.stdin.take().expect("stdin");
    stdin
        .write_all(
            b"{\"id\":1,\"code\":\"graph LR; A-->B\"}\n\xff\n{\"id\":2,\"code\":\"graph LR; A-->B\"}\n",
        )
        .expect("write requests");
    drop(stdin);

    let output = worker.wait_with_output().expect("worker output");
    assert!(output.status.success());
    let replies = String::from_utf8(output.stdout).expect("utf-8 replies");
    let replies: Vec<serde_json::Value> = replies
        .lines()
        .map(|line| serde_json::from_str(line).expect("one JSON object per line"))
        .collect();
    assert_eq!(replies.len(), 3);
    assert_eq!(replies[0]["id"], 1);
    assert_eq!(replies[0]["ok"], true);
    assert_eq!(replies[1]["ok"], false);
    assert!(
        replies[1]["error"]
            .as_str()
            .expect("error string")
            .contains("Invalid JSON request")
    );
    assert_eq!(replies[2]["id"], 2);
    assert_eq!(replies[2]["ok"], true);
}

fn worker_requests(requests: &[&str]) -> Vec<serde_json::Value> {
    let mut worker = cli()
        .arg("--worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn worker");
    let mut stdin = worker.stdin.take().expect("stdin");
    for request in requests {
        stdin.write_all(request.as_bytes()).expect("write request");
        stdin.write_all(b"\n").expect("newline");
    }
    drop(stdin);
    let output = worker.wait_with_output().expect("worker output");
    assert!(output.status.success(), "{}", stderr(&output));
    String::from_utf8(output.stdout)
        .expect("utf-8 replies")
        .lines()
        .map(|line| serde_json::from_str(line).expect("one JSON object per line"))
        .collect()
}

#[test]
fn strict_mode_reports_an_unknown_theme_and_keeps_serving() {
    let replies = worker_requests(&[
        r#"{"id":1,"code":"flowchart LR\nA-->B","theme":"typo"}"#,
        r#"{"id":2,"code":"flowchart LR\nA-->B","theme":"typo","strict":true}"#,
        r#"{"id":3,"code":"flowchart LR\nA-->B","theme":"tokyo-night"}"#,
    ]);

    assert_eq!(replies.len(), 3);
    assert_eq!(replies[0]["ok"], true, "default mode still falls back");
    assert_eq!(
        replies[0].get("errorCode"),
        None,
        "0.3.0 shape is unchanged"
    );

    assert_eq!(replies[1]["id"], 2);
    assert_eq!(replies[1]["ok"], false);
    assert_eq!(replies[1]["errorCode"], "unknown_theme");
    assert!(
        replies[1]["error"]
            .as_str()
            .expect("error string")
            .contains("typo")
    );

    assert_eq!(replies[2]["id"], 3, "the next request is served");
    assert_eq!(replies[2]["ok"], true);
}

#[test]
fn strict_mode_adds_a_parse_code_and_position() {
    let replies = worker_requests(&[
        r#"{"id":1,"code":"flowchart LR\n  A[broken\n","strict":true}"#,
        r#"{"id":2,"code":"flowchart LR\n  A[中文标签\n","strict":true}"#,
        r#"{"id":3,"code":"flowchart LR\n  A[&amp; broken\n","strict":true}"#,
        r#"{"id":4,"code":"flowchart LR\n  A[broken\n"}"#,
    ]);

    // A plain broken label: line 2, column 4 of what the caller wrote.
    assert_eq!(replies[0]["ok"], false);
    assert!(
        replies[0]["errorCode"]
            .as_str()
            .expect("error code")
            .contains("parse"),
        "{}",
        replies[0]
    );
    assert_eq!(replies[0]["line"], 2);
    assert_eq!(replies[0]["column"], 4);

    // A multiline source with Chinese text keeps character-accurate columns.
    assert_eq!(replies[1]["line"], 2);
    assert_eq!(replies[1]["column"], 4);

    // Entity decoding rewrites the source before the parser sees it, so the span no longer
    // maps: the code is reported, the position is omitted rather than guessed.
    assert_eq!(replies[2]["ok"], false);
    assert!(replies[2]["errorCode"].is_string());
    assert_eq!(replies[2].get("line"), None);
    assert_eq!(replies[2].get("column"), None);

    // Without `strict`, the failure keeps the 0.3.0 shape.
    assert_eq!(replies[3]["ok"], false);
    assert_eq!(replies[3].get("errorCode"), None);
    assert_eq!(replies[3].get("line"), None);
}

#[test]
fn render_writes_an_svg_file() {
    let dir = TempDir::new("svg");
    let input = dir.write("diagram.mmd", "flowchart LR\n  A[Start] --> B[Done]\n");
    let output_path = dir.path().join("diagram.svg");

    let output = run(&[
        "render",
        input.to_str().unwrap(),
        "-o",
        output_path.to_str().unwrap(),
    ]);

    assert!(output.status.success(), "{}", stderr(&output));
    let svg = std::fs::read_to_string(&output_path).expect("svg file");
    assert!(svg.starts_with("<svg"), "writes SVG markup: {svg:.40}");
    assert!(output.stdout.is_empty(), "file mode prints no JSON");
}

#[test]
fn render_refuses_to_overwrite_an_existing_file() {
    let dir = TempDir::new("overwrite");
    let input = dir.write("diagram.mmd", "flowchart LR\n  A --> B\n");
    let output_path = dir.path().join("diagram.svg");
    std::fs::write(&output_path, "keep me").expect("existing output");

    let output = run(&[
        "render",
        input.to_str().unwrap(),
        "-o",
        output_path.to_str().unwrap(),
    ]);

    assert!(!output.status.success());
    assert!(stderr(&output).contains("already exists"));
    assert_eq!(
        std::fs::read_to_string(&output_path).expect("existing output"),
        "keep me",
        "the existing file is untouched"
    );
}

#[test]
fn render_reports_a_parse_error_without_creating_the_output() {
    let dir = TempDir::new("parse-error");
    let input = dir.write("diagram.mmd", "flowchart LR\n  A[unterminated\n");
    let output_path = dir.path().join("diagram.svg");

    let output = run(&[
        "render",
        input.to_str().unwrap(),
        "-o",
        output_path.to_str().unwrap(),
    ]);

    assert!(!output.status.success());
    assert!(stderr(&output).contains("error"), "{}", stderr(&output));
    assert!(!output_path.exists(), "no output after a failed render");
}

#[test]
fn render_rejects_unknown_extensions_and_missing_paths() {
    let dir = TempDir::new("usage");
    let input = dir.write("diagram.mmd", "flowchart LR\n  A --> B\n");
    let input = input.to_str().unwrap();

    let unknown = dir.path().join("diagram.txt");
    let output = run(&["render", input, "-o", unknown.to_str().unwrap()]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("unknown output extension"));

    let output = run(&["render", input]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("-o"));

    let output = run(&["render"]);
    assert!(!output.status.success());
}

#[test]
fn unknown_arguments_fail_instead_of_waiting_for_stdin() {
    let output = run(&["--nope"]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("unknown argument"));
}

#[test]
fn render_and_worker_are_exclusive() {
    let dir = TempDir::new("modes");
    let input = dir.write("diagram.mmd", "flowchart LR\n  A --> B\n");
    let output_path = dir.path().join("diagram.svg");

    let output = run(&[
        "render",
        input.to_str().unwrap(),
        "-o",
        output_path.to_str().unwrap(),
        "--worker",
    ]);

    assert!(!output.status.success());
    assert!(stderr(&output).contains("different modes"));
}

#[cfg(feature = "png")]
fn png_size(path: &Path) -> (u32, u32) {
    let bytes = std::fs::read(path).expect("png file");
    let mut reader = png::Decoder::new(std::io::Cursor::new(&bytes))
        .read_info()
        .expect("png header");
    let mut buffer = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buffer).expect("png data");
    (info.width, info.height)
}

#[cfg(feature = "png")]
#[test]
fn render_writes_a_png_at_the_requested_scale() {
    let dir = TempDir::new("png");
    let input = dir.write("diagram.mmd", "flowchart LR\n  开始 --> 结束\n");
    let input = input.to_str().unwrap();
    let one = dir.path().join("one.png");
    let two = dir.path().join("two.png");

    for (path, scale) in [(&one, "1"), (&two, "2")] {
        let output = run(&[
            "render",
            input,
            "-o",
            path.to_str().unwrap(),
            "--scale",
            scale,
        ]);
        assert!(output.status.success(), "{}", stderr(&output));
    }

    let bytes = std::fs::read(&one).expect("png file");
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "PNG signature");

    let (width, height) = png_size(&one);
    let (double_width, double_height) = png_size(&two);
    assert!(width > 100 && height > 20, "diagram: {width}x{height}");
    assert!(
        double_width.abs_diff(width * 2) <= 2 && double_height.abs_diff(height * 2) <= 2,
        "scale 2 is twice scale 1: {width}x{height} -> {double_width}x{double_height}"
    );
}

#[cfg(not(feature = "png"))]
#[test]
fn png_output_explains_the_missing_feature() {
    let dir = TempDir::new("no-png");
    let input = dir.write("diagram.mmd", "flowchart LR\n  A --> B\n");
    let output_path = dir.path().join("diagram.png");

    let output = run(&[
        "render",
        input.to_str().unwrap(),
        "-o",
        output_path.to_str().unwrap(),
    ]);

    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("--features cli,png"),
        "{}",
        stderr(&output)
    );
    assert!(!output_path.exists());
}
