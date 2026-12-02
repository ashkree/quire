//! CLI integration tests for `quire app add` and `quire app list` (INTAKE-1, INTAKE-5, INTAKE-6, CLI-1, CLI-2).

use std::process::Command;
use tempfile::TempDir;

#[test]
fn test_cli_app_add_and_list_human_and_json() {
    let data_dir = TempDir::new().expect("data dir must be created");
    let jd_dir = TempDir::new().expect("jd dir must be created");
    let jd_file = jd_dir.path().join("jd.txt");
    std::fs::write(
        &jd_file,
        "Rust Systems Engineer wanted to build local apps.",
    )
    .expect("write jd");

    // 1. Initial list should be empty
    let list_empty_output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args(["app", "list"])
        .output()
        .expect("app list must succeed");
    assert_eq!(list_empty_output.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&list_empty_output.stdout).contains("No applications found."));

    let list_empty_json = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args(["app", "list", "--json"])
        .output()
        .expect("app list --json must succeed");
    assert_eq!(list_empty_json.status.code(), Some(0));
    let json_val: serde_json::Value =
        serde_json::from_slice(&list_empty_json.stdout).expect("must parse json");
    assert_eq!(json_val, serde_json::json!([]));

    // 2. Add an application
    let add_output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args([
            "app",
            "add",
            "--company",
            "Acme Corp",
            "--role",
            "Senior Engineer",
            "--jd-file",
            jd_file.to_str().unwrap(),
            "--url",
            "https://example.com/jobs/1",
        ])
        .output()
        .expect("app add must succeed");

    assert_eq!(
        add_output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&add_output.stderr)
    );
    let app_id = String::from_utf8_lossy(&add_output.stdout)
        .trim()
        .to_string();
    assert!(!app_id.is_empty(), "app id must not be empty");

    // 3. List applications human format
    let list_output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args(["app", "list"])
        .output()
        .expect("app list must succeed");
    assert_eq!(list_output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&list_output.stdout);
    assert!(stdout.contains(&app_id));
    assert!(stdout.contains("Acme Corp"));
    assert!(stdout.contains("Senior Engineer"));
    assert!(stdout.contains("new"));
    assert!(stdout.contains("none"));

    // 4. List applications JSON format
    let list_json_output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args(["app", "list", "--json"])
        .output()
        .expect("app list --json must succeed");
    assert_eq!(list_json_output.status.code(), Some(0));
    let apps_json: serde_json::Value =
        serde_json::from_slice(&list_json_output.stdout).expect("must parse json");
    let apps_arr = apps_json.as_array().expect("must be array");
    assert_eq!(apps_arr.len(), 1);
    assert_eq!(apps_arr[0]["id"], app_id);
    assert_eq!(apps_arr[0]["company"], "Acme Corp");
    assert_eq!(apps_arr[0]["role"], "Senior Engineer");
    assert_eq!(apps_arr[0]["status"], "new");
    assert_eq!(apps_arr[0]["latest_artifact_state"], "none");
    assert_eq!(apps_arr[0]["artifact_state"], "none");
    assert_eq!(apps_arr[0]["source_url"], "https://example.com/jobs/1");
}

#[test]
fn test_cli_app_add_intake_5_truncation_warning() {
    let data_dir = TempDir::new().expect("data dir must be created");
    let jd_dir = TempDir::new().expect("jd dir must be created");
    let jd_file = jd_dir.path().join("long_jd.txt");
    let long_text = "X".repeat(50_050);
    std::fs::write(&jd_file, long_text).expect("write long jd");

    let add_output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args([
            "app",
            "add",
            "--company",
            "Big Tech",
            "--role",
            "Staff Engineer",
            "--jd-file",
            jd_file.to_str().unwrap(),
        ])
        .output()
        .expect("app add must succeed");

    assert_eq!(add_output.status.code(), Some(0));
    let stderr = String::from_utf8_lossy(&add_output.stderr);
    assert!(
        stderr.contains("exceeds 50000 characters and was truncated"),
        "stderr was: {}",
        stderr
    );
    let app_id = String::from_utf8_lossy(&add_output.stdout)
        .trim()
        .to_string();
    assert!(!app_id.is_empty());
}

#[test]
fn test_cli_app_add_intake_6_duplicate_source_url_warning() {
    let data_dir = TempDir::new().expect("data dir must be created");
    let jd_dir = TempDir::new().expect("jd dir must be created");
    let jd_file = jd_dir.path().join("jd.txt");
    std::fs::write(&jd_file, "Short JD").expect("write jd");

    let url = "https://example.com/job/42";

    // First add
    let add1 = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args([
            "app",
            "add",
            "--company",
            "Company A",
            "--role",
            "Role A",
            "--jd-file",
            jd_file.to_str().unwrap(),
            "--url",
            url,
        ])
        .output()
        .expect("app add must succeed");
    assert_eq!(add1.status.code(), Some(0));
    let id1 = String::from_utf8_lossy(&add1.stdout).trim().to_string();
    let stderr1 = String::from_utf8_lossy(&add1.stderr);
    assert!(!stderr1.contains("already exists"));

    // Second add with duplicate url
    let add2 = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args([
            "app",
            "add",
            "--company",
            "Company B",
            "--role",
            "Role B",
            "--jd-file",
            jd_file.to_str().unwrap(),
            "--url",
            url,
        ])
        .output()
        .expect("second app add must succeed");
    assert_eq!(add2.status.code(), Some(0));
    let id2 = String::from_utf8_lossy(&add2.stdout).trim().to_string();
    assert_ne!(id1, id2);

    let stderr2 = String::from_utf8_lossy(&add2.stderr);
    assert!(
        stderr2.contains("already exists"),
        "stderr was: {}",
        stderr2
    );
    assert!(stderr2.contains(&id1));
}

#[test]
fn test_cli_app_add_missing_jd_file_fails_code_1() {
    let data_dir = TempDir::new().expect("data dir must be created");
    let output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args([
            "app",
            "add",
            "--company",
            "Company",
            "--role",
            "Role",
            "--jd-file",
            "nonexistent_file_path.txt",
        ])
        .output()
        .expect("must run");

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Error reading jd file"));
}

#[test]
fn test_cli_app_add_neither_jd_file_nor_url_fails_code_1() {
    let data_dir = TempDir::new().expect("data dir must be created");
    let output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args(["app", "add", "--company", "Company", "--role", "Role"])
        .output()
        .expect("must run");

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("either --jd-file <path> or --url <url> must be provided"));
}

/// Serve one HTML job page on a loopback port; returns its URL and the server thread.
fn serve_job_page_once() -> (String, std::thread::JoinHandle<()>) {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let server = TcpListener::bind("127.0.0.1:0").expect("bind tcp");
    let addr = server.local_addr().expect("local addr");
    let url = format!("http://127.0.0.1:{}/jobs/lead", addr.port());

    let server_thread = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = server.accept() {
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf);
            let body = r##"
                <html>
                <head><title>Job Page</title></head>
                <body>
                    <nav><a href="#">Navigation Links</a></nav>
                    <h1>Rust Lead Engineer</h1>
                    <p>Globex Corp is hiring a Rust Lead Engineer &mdash; fully remote.</p>
                    <footer>Company footer &copy; 2026</footer>
                </body>
                </html>
            "##;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
    });
    (url, server_thread)
}

/// Run `quire app add --url` with `answer` typed at the INTAKE-3 confirmation prompt.
fn run_app_add_url(data_dir: &TempDir, url: &str, answer: &str) -> std::process::Output {
    use std::io::Write;
    use std::process::Stdio;

    let mut child = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args([
            "app",
            "add",
            "--company",
            "Globex Corp",
            "--role",
            "Rust Lead",
            "--url",
            url,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("must run");
    child
        .stdin
        .take()
        .expect("stdin piped")
        .write_all(answer.as_bytes())
        .expect("write answer");
    child.wait_with_output().expect("must finish")
}

// INTAKE-3 failing side: declining (or closed stdin) saves nothing and exits 1.
#[test]
fn test_cli_app_add_url_declined_saves_nothing() {
    for answer in ["n\n", ""] {
        let (url, server_thread) = serve_job_page_once();
        let data_dir = TempDir::new().expect("data dir must be created");
        let output = run_app_add_url(&data_dir, &url, answer);
        server_thread.join().expect("server thread must finish");

        assert_eq!(output.status.code(), Some(1), "answer {answer:?}");
        assert!(String::from_utf8_lossy(&output.stdout).trim().is_empty());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("Rust Lead Engineer"),
            "preview shown: {stderr}"
        );
        assert!(stderr.contains("Not saved"));

        let list = Command::new(env!("CARGO_BIN_EXE_quire"))
            .env("QUIRE_DATA_DIR", data_dir.path())
            .args(["app", "list", "--json"])
            .output()
            .expect("app list must run");
        let apps: serde_json::Value = serde_json::from_slice(&list.stdout).expect("json");
        assert_eq!(apps, serde_json::json!([]));
    }
}

#[tokio::test]
async fn test_cli_app_add_url_fetches_and_records_fetched_at() {
    let (url, server_thread) = serve_job_page_once();

    let data_dir = TempDir::new().expect("data dir must be created");
    // INTAKE-3: the fetched text is shown and saved only after the user answers yes.
    let add_output = run_app_add_url(&data_dir, &url, "y\n");
    assert!(String::from_utf8_lossy(&add_output.stderr).contains("Save this job description?"));

    server_thread.join().expect("server thread must finish");

    assert_eq!(
        add_output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&add_output.stderr)
    );

    let app_id = String::from_utf8_lossy(&add_output.stdout)
        .trim()
        .to_string();
    assert!(!app_id.is_empty());

    let paths = quire_core::QuirePaths::from_base_dir(data_dir.path().to_path_buf());
    let pool = quire_core::init_pool(&paths).await.expect("init pool");
    let app = quire_core::get_application(&pool, &app_id)
        .await
        .expect("query application")
        .expect("application must exist in db");

    assert_eq!(app.company, "Globex Corp");
    assert_eq!(app.role, "Rust Lead");
    assert_eq!(app.source_url.as_deref(), Some(url.as_str()));
    assert!(
        app.jd_fetched_at.is_some(),
        "jd_fetched_at must be populated"
    );
    assert!(app.jd_text.contains("Rust Lead Engineer"));
    assert!(app
        .jd_text
        .contains("Globex Corp is hiring a Rust Lead Engineer — fully remote."));
    assert!(!app.jd_text.contains("Navigation Links"));
    assert!(!app.jd_text.contains("Company footer"));
}

#[test]
fn test_cli_app_add_unreachable_url_fails_code_1() {
    let data_dir = TempDir::new().expect("data dir must be created");
    let output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args([
            "app",
            "add",
            "--company",
            "Fail Co",
            "--role",
            "Dev",
            "--url",
            "http://127.0.0.1:1/nonexistent",
        ])
        .output()
        .expect("must run");

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Error fetching job description from URL"));
}
