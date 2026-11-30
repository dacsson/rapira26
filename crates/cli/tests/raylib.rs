#![cfg(all(feature = "ffi", target_os = "linux"))]
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn raylib_demo_compiles_without_opening_a_window() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_рапик"))
        .current_dir(&root)
        .args([
            "--дамп",
            "rbc-ir",
            "--путь-стд",
            "std",
            "examples/14_raylib_text.rap",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("CALL Native 4"));
}

#[test]
#[ignore = "opens a desktop window; run explicitly with --ignored --nocapture"]
fn raylib_russian_text_smoke() {
    if std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none() {
        eprintln!("SKIP graphics smoke: no desktop display available");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let directory =
        std::env::temp_dir().join(format!("rapira_raylib_smoke_{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    // raylib 6 prefixes its working directory even for absolute screenshot paths.
    let relative_screenshot = format!("target/raylib-demo-{}.png", std::process::id());
    let screenshot = root.join(&relative_screenshot);
    let launcher = directory.join("smoke.rap");
    let filename = relative_screenshot.as_str();
    assert!(!filename.contains(['"', '\n', '\r']));
    std::fs::write(
        &launcher,
        format!("подкл \"raylib_demo\" (показать)\nвывод: показать(12, \"{filename}\")\n"),
    )
    .unwrap();
    let log_path = directory.join("raylib.log");
    let log = std::fs::File::create(&log_path).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_рапик"))
        .current_dir(&root)
        .args(["--путь-стд", "std", "--путь-модулей", "examples"])
        .arg(&launcher)
        .stdout(Stdio::from(log.try_clone().unwrap()))
        .stderr(Stdio::from(log))
        .spawn()
        .unwrap();
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if start.elapsed() > Duration::from_secs(20) {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!(
                "raylib smoke timed out: {}",
                std::fs::read_to_string(&log_path).unwrap()
            );
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let log = std::fs::read_to_string(&log_path).unwrap();
    assert!(status.success(), "{log}");
    assert!(log.lines().any(|line| line.trim() == "да"), "{log}");
    let screenshot_bytes = std::fs::read(&screenshot).expect("raylib must capture a screenshot");
    assert!(screenshot_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert_eq!(
        u32::from_be_bytes(screenshot_bytes[16..20].try_into().unwrap()),
        800
    );
    assert_eq!(
        u32::from_be_bytes(screenshot_bytes[20..24].try_into().unwrap()),
        450
    );
    assert!(
        log.matches("Unloaded texture data from VRAM").count() >= 2,
        "font and default textures must be freed: {log}"
    );
    let font_unload = log
        .find("Unloaded texture data from VRAM")
        .expect("font cleanup must be logged");
    let window_close = log
        .rfind("Window closed")
        .expect("window cleanup must be logged");
    assert!(font_unload < window_close, "{log}");
    eprintln!("Screenshot: {}\n{log}", screenshot.display());
}
