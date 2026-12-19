// Jynx-Setup: a small installer. It downloads the Jynx app onto this PC,
// adds Desktop and Start Menu shortcuts, and opens it. Jynx then updates itself.
#![windows_subsystem = "windows"]

use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    window::WindowBuilder,
};
use wry::{WebContext, WebViewBuilder};

const REPO: &str = "Ryverwatch/SKOOLchat.for.Windows";
const APP_EXE: &str = "Jynx.exe";
const PS_TLS: &str = "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; $ProgressPreference = 'SilentlyContinue'; ";

#[derive(Debug)]
enum UserEvent {
    Status(String),
    Failed(String),
    Done,
    Retry,
}

const SETUP_HTML: &str = r#"<!doctype html>
<html>
<head>
<meta charset="utf-8">
<title>Jynx Setup</title>
<style>
  html, body { height: 100%; margin: 0; }
  body {
    display: flex; align-items: center; justify-content: center;
    font-family: "Segoe UI", sans-serif; background: #111; color: #fff; text-align: center;
  }
  .card { padding: 24px; }
  h1 { font-size: 26px; margin: 0 0 12px; }
  p { color: #bbb; line-height: 1.5; margin: 0; }
  button {
    display: none; margin-top: 18px; padding: 10px 24px; font-size: 15px;
    border: 0; border-radius: 8px; background: #4f46e5; color: #fff; cursor: pointer;
  }
</style>
</head>
<body>
  <div class="card">
    <h1>Jynx</h1>
    <p id="msg">Getting things ready...</p>
    <button id="retry" onclick="window.ipc.postMessage('retry')">Try again</button>
  </div>
  <script>
    function setMsg(t) {
      document.getElementById('msg').textContent = t;
      document.getElementById('retry').style.display = 'none';
    }
    function fail(t) {
      document.getElementById('msg').textContent = t;
      document.getElementById('retry').style.display = 'inline-block';
    }
  </script>
</body>
</html>"#;

/// Where Jynx gets installed. The shortcuts point here, and updates replace the file in place.
fn install_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("Programs").join("Jynx")
}

/// Run a PowerShell command without showing a window. Returns the error text if it fails.
fn run_powershell(script: &str) -> Result<String, String> {
    let out = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ])
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|e| format!("Couldn't start PowerShell: {}", e))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let short: String = err.chars().take(160).collect();
        Err(short)
    }
}

/// Check the downloaded file. Security software can briefly lock a new download, so retry a few times.
fn check_download(path: &std::path::Path) -> Result<(), String> {
    let mut last_err = String::new();
    for _ in 0..8 {
        match std::fs::read(path) {
            Ok(bytes) => {
                if bytes.len() <= 100_000 {
                    return Err(format!(
                        "The download was too small ({} bytes). Please try again in a minute.",
                        bytes.len()
                    ));
                }
                if !bytes.starts_with(b"MZ") {
                    return Err("The download wasn't a Windows program. Please try again in a minute.".to_string());
                }
                return Ok(());
            }
            Err(e) => {
                last_err = e.to_string();
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    }
    Err(format!(
        "Couldn't read the downloaded file. Antivirus may have blocked it: {}",
        last_err
    ))
}

/// Download Jynx, put it in place and create the shortcuts. Returns the path to Jynx.exe.
fn install(status: impl Fn(&str)) -> Result<PathBuf, String> {
    let dir = install_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Couldn't create the install folder: {}", e))?;
    let target = dir.join(APP_EXE);
    let tmp = dir.join("download.tmp");

    status("Downloading Jynx...");
    let script = format!(
        "{}Invoke-WebRequest -UseBasicParsing -Uri 'https://github.com/{}/releases/download/latest/{}' -OutFile '{}' -TimeoutSec 600",
        PS_TLS,
        REPO,
        APP_EXE,
        tmp.display()
    );
    if let Err(e) = run_powershell(&script) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!(
            "Couldn't download Jynx. Check your internet connection and try again. ({})",
            e
        ));
    }

    // Make sure we really downloaded a Windows program.
    if let Err(e) = check_download(&tmp) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }

    status("Installing...");
    let old = dir.join("Jynx.old");
    let _ = std::fs::remove_file(&old);
    if target.exists() && std::fs::rename(&target, &old).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return Err("Jynx is open. Close it and try again.".to_string());
    }
    if std::fs::rename(&tmp, &target).is_err() {
        let _ = std::fs::rename(&old, &target);
        return Err("Couldn't install Jynx. Please try again.".to_string());
    }
    let _ = std::fs::remove_file(&old);

    // Desktop and Start Menu shortcuts. They point at the installed file,
    // which updates replace in place, so the same shortcut keeps working.
    status("Creating shortcuts...");
    let shortcut_script = r#"
$w = New-Object -ComObject WScript.Shell
foreach ($d in @([Environment]::GetFolderPath('Desktop'), [Environment]::GetFolderPath('Programs'))) {
  $s = $w.CreateShortcut((Join-Path $d 'Jynx.lnk'))
  $s.TargetPath = 'EXE_PATH'
  $s.WorkingDirectory = 'DIR_PATH'
  $s.IconLocation = 'EXE_PATH,0'
  $s.Description = 'Jynx'
  $s.Save()
}
"#
    .replace("EXE_PATH", &target.display().to_string())
    .replace("DIR_PATH", &dir.display().to_string());
    let _ = run_powershell(&shortcut_script);

    Ok(target)
}

fn start_install(proxy: EventLoopProxy<UserEvent>) {
    std::thread::spawn(move || {
        let p = proxy.clone();
        let result = install(|m| {
            let _ = p.send_event(UserEvent::Status(m.to_string()));
        });
        match result {
            Ok(exe) => {
                let _ = p.send_event(UserEvent::Status("Opening Jynx...".to_string()));
                if let Some(dir) = exe.parent() {
                    let _ = Command::new(&exe).current_dir(dir).spawn();
                }
                let _ = proxy.send_event(UserEvent::Done);
            }
            Err(e) => {
                let _ = proxy.send_event(UserEvent::Failed(e));
            }
        }
    });
}

/// Make text safe to put inside a JavaScript string.
fn js_escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('\'', "\\'")
        .replace('\n', " ")
        .replace('\r', " ")
}

fn window_icon() -> Option<tao::window::Icon> {
    const RGBA: &[u8] = include_bytes!("../icon_64.rgba");
    tao::window::Icon::from_rgba(RGBA.to_vec(), 64, 64).ok()
}

fn main() {
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let ipc_proxy = proxy.clone();

    let window = WindowBuilder::new()
        .with_title(format!(
            "Jynx Setup (build {})",
            option_env!("BUILD_NUMBER").unwrap_or("local")
        ))
        .with_inner_size(LogicalSize::new(440.0, 280.0))
        .with_resizable(false)
        .with_maximizable(false)
        .with_window_icon(window_icon())
        .build(&event_loop)
        .expect("Failed to create window");

    // Keep the installer's browser data in a temp folder so it doesn't leave clutter beside the exe.
    let mut context = WebContext::new(Some(std::env::temp_dir().join("JynxSetup")));

    let webview = WebViewBuilder::with_web_context(&mut context)
        .with_html(SETUP_HTML)
        .with_ipc_handler(move |req| {
            if req.body() == "retry" {
                let _ = ipc_proxy.send_event(UserEvent::Retry);
            }
        })
        .build(&window)
        .expect(
            "Failed to start WebView2. Install the WebView2 Runtime from \
             https://developer.microsoft.com/microsoft-edge/webview2/",
        );

    start_install(proxy.clone());

    event_loop.run(move |event, _, control_flow| {
        let _ = &window;
        *control_flow = ControlFlow::Wait;

        match event {
            Event::UserEvent(UserEvent::Status(m)) => {
                let _ = webview.evaluate_script(&format!("setMsg('{}')", js_escape(&m)));
            }
            Event::UserEvent(UserEvent::Failed(m)) => {
                let _ = webview.evaluate_script(&format!("fail('{}')", js_escape(&m)));
            }
            Event::UserEvent(UserEvent::Retry) => {
                let _ = webview.evaluate_script("setMsg('Trying again...')");
                start_install(proxy.clone());
            }
            Event::UserEvent(UserEvent::Done) => *control_flow = ControlFlow::Exit,
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *control_flow = ControlFlow::Exit,
            _ => {}
        }
    });
}
