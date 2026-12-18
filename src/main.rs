// Hide the console window in release builds.
#![windows_subsystem = "windows"]

use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use tao::{
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::WindowBuilder,
};
use wry::{WebContext, WebViewBuilder};

const APP_NAME: &str = "SKOOLchat Windows";
const SITE_URL: &str = "https://jynx.figma.site";
const SITE_HOST: &str = "jynx.figma.site:443";

#[derive(Debug)]
enum UserEvent {
    Retry,
    ShowOffline,
    UpdateAvailable(u32),
    UpdateDownloaded(bool),
    WinCmd(String),
}

const OFFLINE_HTML: &str = r#"<!doctype html>
<html>
<head>
<meta charset="utf-8">
<title>SKOOLchat Windows</title>
<style>
  html, body { height: 100%; margin: 0; }
  body {
    display: flex; align-items: center; justify-content: center;
    font-family: "Segoe UI", sans-serif; background: #f5f5f7; color: #222;
  }
  .card { text-align: center; max-width: 420px; padding: 32px; }
  h1 { font-size: 24px; margin: 0 0 12px; }
  p { color: #555; line-height: 1.5; }
  button {
    margin-top: 16px; padding: 10px 24px; font-size: 16px;
    border: 0; border-radius: 8px; background: #4f46e5; color: #fff; cursor: pointer;
  }
  button:hover { background: #4338ca; }
</style>
</head>
<body>
  <div class="card">
    <h1>Can't connect</h1>
    <p>SKOOLchat Windows couldn't reach the website. Check your internet connection and try again.</p>
    <button onclick="window.ipc.postMessage('retry')">Try again</button>
  </div>
</body>
</html>"#;

/// Quick check that the site is reachable (DNS + TCP connect, 4 second timeout).
fn site_reachable() -> bool {
    match SITE_HOST.to_socket_addrs() {
        Ok(addrs) => addrs
            .into_iter()
            .any(|a| TcpStream::connect_timeout(&a, Duration::from_secs(4)).is_ok()),
        Err(_) => false,
    }
}

/// Where WebView2 keeps cookies/login sessions, so users stay signed in.
fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("SKOOLchatWindows")
}

/// Pull the host name out of a URL, e.g. "https://a.b.com:443/x" -> "a.b.com".
fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit('@').next()?;
    let host = authority.split(':').next()?;
    Some(host.to_lowercase())
}

/// Pages that stay inside the app. Everything else opens in the default browser.
fn is_internal(url: &str) -> bool {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return true; // about:blank, data:, blob: etc. stay in the app
    }
    match host_of(url) {
        Some(h) => {
            h == "figma.site"
                || h.ends_with(".figma.site")
                || h == "figma.com"
                || h.ends_with(".figma.com")
        }
        None => true,
    }
}

/// Open a link in the user's default browser (no console window flashes).
fn open_in_default_browser(url: &str) {
    use std::os::windows::process::CommandExt;
    // Safety: only ever hand web, mail and phone links to Windows.
    let ok = url.starts_with("http://")
        || url.starts_with("https://")
        || url.starts_with("mailto:")
        || url.starts_with("tel:");
    if !ok {
        return;
    }
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let _ = std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

/// Window/taskbar icon (64x64 raw RGBA baked into the exe).
fn window_icon() -> Option<tao::window::Icon> {
    const RGBA: &[u8] = include_bytes!("../icon_64.rgba");
    tao::window::Icon::from_rgba(RGBA.to_vec(), 64, 64).ok()
}


const LINK_SCRIPT: &str = r#"
(function () {
  function external(u) {
    try {
      var x = new URL(u, location.href);
      if (['http:', 'https:', 'mailto:', 'tel:'].indexOf(x.protocol) < 0) return null;
      var h = x.hostname.toLowerCase();
      if (h === 'figma.site' || h.endsWith('.figma.site') ||
          h === 'figma.com' || h.endsWith('.figma.com')) return null;
      return x.href;
    } catch (e) { return null; }
  }
  function web(u) {
    try {
      var x = new URL(u, location.href);
      if (['http:', 'https:', 'mailto:', 'tel:'].indexOf(x.protocol) < 0) return null;
      return x.href;
    } catch (e) { return null; }
  }
  document.addEventListener('click', function (e) {
    var a = e.target && e.target.closest ? e.target.closest('a[href]') : null;
    if (!a) return;
    var u = external(a.href);
    if (!u && a.target === '_blank') u = web(a.href);
    if (u) {
      e.preventDefault();
      e.stopPropagation();
      window.ipc.postMessage('open:' + u);
    }
  }, true);
  var realOpen = window.open;
  window.open = function (u) {
    var x = u ? web(u) : null;
    if (x) { window.ipc.postMessage('open:' + x); return null; }
    return null;
  };
})();
"#;


const DEVICE_SCRIPT: &str = r#"
(function () {
  if (window.top !== window) return;
  var MIC = 'skc_mic', SPK = 'skc_spk';
  function get(k) { try { return localStorage.getItem(k) || ''; } catch (e) { return ''; } }
  function put(k, v) { try { localStorage.setItem(k, v); } catch (e) {} }

  // Use the chosen microphone whenever the site asks for audio input.
  var md = navigator.mediaDevices;
  var realGUM = null;
  if (md && md.getUserMedia) {
    realGUM = md.getUserMedia.bind(md);
    md.getUserMedia = function (orig) {
      var c = orig;
      try {
        var id = get(MIC);
        if (id && c && c.audio) {
          var a = c.audio === true ? {} : Object.assign({}, c.audio);
          if (!a.deviceId) a.deviceId = { exact: id };
          c = Object.assign({}, c, { audio: a });
        }
      } catch (e) {}
      return realGUM(c).catch(function (err) {
        if (err && err.name === 'OverconstrainedError') return realGUM(orig);
        throw err;
      });
    };
  }

  // Send sound to the chosen speakers.
  function applySink(el) {
    var id = get(SPK);
    if (id && el && el.setSinkId && el.sinkId !== id) {
      try { el.setSinkId(id).catch(function () {}); } catch (e) {}
    }
  }
  ['play', 'loadedmetadata'].forEach(function (ev) {
    document.addEventListener(ev, function (e) { applySink(e.target); }, true);
  });
  var AC = window.AudioContext;
  if (AC && AC.prototype.setSinkId) {
    var realResume = AC.prototype.resume;
    AC.prototype.resume = function () {
      var id = get(SPK);
      if (id) { try { this.setSinkId(id); } catch (e) {} }
      return realResume.apply(this, arguments);
    };
  }

  function build() {
    if (document.getElementById('skc-bar') || !document.body) return;
    var H = 34;

    // Top bar with the app name and the two audio buttons.
    var bar = document.createElement('div');
    bar.id = 'skc-bar';
    bar.style.cssText = 'position:fixed;top:0;left:0;right:0;height:' + H + 'px;z-index:2147483647;' +
      'display:flex;align-items:center;gap:10px;padding:0 12px;box-sizing:border-box;' +
      'background:#111;color:#fff;font:600 14px Segoe UI,Arial,sans-serif;';
    var title = document.createElement('span');
    title.textContent = 'SKOOLchat Windows';
    title.style.cssText = 'margin-right:6px;';
    function mk(text) {
      var b = document.createElement('button');
      b.textContent = text;
      b.style.cssText = 'border:0;border-radius:8px;padding:5px 10px;background:#2b2b2b;color:#fff;' +
        'font:13px Segoe UI,Arial,sans-serif;cursor:pointer;';
      return b;
    }
    var micBtn = mk('\u{1F3A4} Microphone');
    var spkBtn = mk('\u{1F50A} Speakers');
    bar.appendChild(title);
    bar.appendChild(micBtn);
    bar.appendChild(spkBtn);

    // "New Version Available" popup. It shows every time the app opens until you update.
    function ubtn(id, text, primary) {
      return '<button id="' + id + '" style="padding:10px 14px;border:0;border-radius:8px;cursor:pointer;' +
        'font:14px Segoe UI,Arial,sans-serif;' +
        (primary ? 'background:#4f46e5;color:#fff;' : 'background:#eee;color:#111;') + '">' + text + '</button>';
    }
    function showUpdate() {
      if (document.getElementById('skc-update') || !document.body) return;
      var ov = document.createElement('div');
      ov.id = 'skc-update';
      ov.style.cssText = 'position:fixed;top:0;left:0;right:0;bottom:0;z-index:2147483647;' +
        'background:rgba(0,0,0,.55);display:flex;align-items:center;justify-content:center;';
      var box = document.createElement('div');
      box.style.cssText = 'width:min(420px,90vw);padding:22px;border-radius:14px;background:#fff;color:#111;' +
        'font:14px Segoe UI,Arial,sans-serif;box-shadow:0 10px 40px rgba(0,0,0,.45);';
      box.innerHTML =
        '<div style="font-size:18px;font-weight:600;margin-bottom:8px">New Version Available</div>' +
        '<div id="skc-upd-msg" style="margin-bottom:16px;color:#444;line-height:1.4">' +
        'A new version of SKOOLchat Windows is ready. This message will keep showing each time you open ' +
        'the app until you update.</div>' +
        '<div style="display:flex;flex-direction:column;gap:8px">' +
        ubtn('skc-upd-auto', 'Download and install automatically', true) +
        ubtn('skc-upd-gh', 'Open the GitHub download page', false) +
        ubtn('skc-upd-close', 'Close', false) +
        '</div>';
      ov.appendChild(box);
      document.body.appendChild(ov);
      document.getElementById('skc-upd-auto').addEventListener('click', function () {
        this.disabled = true;
        this.style.opacity = '.6';
        document.getElementById('skc-upd-msg').textContent =
          'Downloading the new version. SKOOLchat will restart when it is ready...';
        send('win:autoupdate');
      });
      document.getElementById('skc-upd-gh').addEventListener('click', function () {
        send('open:https://github.com/Ryverwatch/SKOOLchat.for.Windows/releases/latest');
      });
      document.getElementById('skc-upd-close').addEventListener('click', function () {
        ov.remove();
        send('win:dismiss');
      });
    }
    window.skcShowUpdate = showUpdate;
    window.skcUpdateMsg = function (t) {
      var m = document.getElementById('skc-upd-msg');
      if (m) m.textContent = t;
      var a = document.getElementById('skc-upd-auto');
      if (a) { a.disabled = false; a.style.opacity = '1'; }
    };

    // Window controls (the native title bar is hidden).
    function send(m) { try { window.ipc.postMessage(m); } catch (e) {} }
    var ctl = document.createElement('div');
    ctl.style.cssText = 'margin-left:auto;margin-right:-12px;display:flex;height:100%;';
    function cbtn(text, cmd, hover) {
      var b = document.createElement('button');
      b.textContent = text;
      b.style.cssText = 'width:46px;height:100%;border:0;background:transparent;color:#fff;' +
        'font:14px Segoe UI,Arial,sans-serif;cursor:pointer;';
      b.addEventListener('mouseenter', function () { b.style.background = hover; });
      b.addEventListener('mouseleave', function () { b.style.background = 'transparent'; });
      b.addEventListener('click', function () { send('win:' + cmd); });
      ctl.appendChild(b);
    }
    cbtn('–', 'min', '#333');
    cbtn('□', 'max', '#333');
    cbtn('✕', 'close', '#c42b1c');
    bar.appendChild(ctl);

    // Drag the window by the bar, double-click to maximize/restore.
    bar.addEventListener('mousedown', function (e) {
      if (e.button === 0 && (e.target === bar || e.target === title)) send('win:drag');
    });
    bar.addEventListener('dblclick', function (e) {
      if (e.target === bar || e.target === title) send('win:max');
    });
    document.body.appendChild(bar);
    send('win:barready');

    // Invisible edge handles so the window can still be resized.
    function isMax() {
      return window.innerWidth >= screen.availWidth - 2 && window.innerHeight >= screen.availHeight - 2;
    }
    [['n', 'top:0;left:8px;right:8px;height:5px;cursor:ns-resize'],
     ['s', 'bottom:0;left:8px;right:8px;height:5px;cursor:ns-resize'],
     ['w', 'left:0;top:8px;bottom:8px;width:5px;cursor:ew-resize'],
     ['e', 'right:0;top:8px;bottom:8px;width:5px;cursor:ew-resize'],
     ['nw', 'top:0;left:0;width:8px;height:8px;cursor:nwse-resize'],
     ['se', 'bottom:0;right:0;width:8px;height:8px;cursor:nwse-resize'],
     ['ne', 'top:0;right:0;width:8px;height:8px;cursor:nesw-resize'],
     ['sw', 'bottom:0;left:0;width:8px;height:8px;cursor:nesw-resize']
    ].forEach(function (h) {
      var d = document.createElement('div');
      d.style.cssText = 'position:fixed;z-index:2147483647;' + h[1];
      d.addEventListener('mousedown', function (e) {
        if (e.button === 0 && !isMax()) { e.preventDefault(); send('win:resize:' + h[0]); }
      });
      document.body.appendChild(d);
    });

    // Push the page down so the bar doesn't cover it.
    document.documentElement.style.setProperty('padding-top', H + 'px', 'important');

    var menu = document.createElement('div');
    menu.style.cssText = 'position:fixed;top:' + (H + 4) + 'px;z-index:2147483647;min-width:260px;' +
      'max-width:380px;max-height:60vh;overflow:auto;padding:6px;border-radius:10px;background:#fff;' +
      'color:#111;font:14px Segoe UI,Arial,sans-serif;box-shadow:0 6px 24px rgba(0,0,0,.35);display:none;';
    document.body.appendChild(menu);
    var current = null;

    function closeMenu() { menu.style.display = 'none'; current = null; }

    function openMenu(kind, anchor) {
      if (current === kind) { closeMenu(); return; }
      current = kind;
      var isMic = kind === 'mic';
      var key = isMic ? MIC : SPK;
      menu.style.left = Math.max(4, anchor.getBoundingClientRect().left) + 'px';
      menu.style.display = 'block';
      menu.textContent = 'Loading devices...';

      // Ask for mic access once so Windows shows the real device names.
      var unlock = realGUM ? realGUM({ audio: true }).then(function (st) {
        st.getTracks().forEach(function (t) { t.stop(); });
      }).catch(function () {}) : Promise.resolve();

      unlock.then(function () {
        return md && md.enumerateDevices ? md.enumerateDevices() : [];
      }).then(function (devs) {
        if (current !== kind) return;
        var list = devs.filter(function (d) { return d.kind === (isMic ? 'audioinput' : 'audiooutput'); });
        var saved = get(key);
        menu.textContent = '';
        function item(label, id) {
          var b = document.createElement('button');
          var on = id === saved;
          b.textContent = (on ? '\u2713  ' : '\u00A0\u00A0\u00A0\u00A0') + label;
          b.style.cssText = 'display:block;width:100%;text-align:left;border:0;border-radius:6px;' +
            'padding:8px 10px;cursor:pointer;font:14px Segoe UI,Arial,sans-serif;color:#111;' +
            'background:' + (on ? '#e8e8ff' : 'transparent') + ';';
          b.addEventListener('mouseenter', function () { if (!on) b.style.background = '#f1f1f1'; });
          b.addEventListener('mouseleave', function () { if (!on) b.style.background = 'transparent'; });
          b.addEventListener('click', function () {
            put(key, id);
            if (!isMic) document.querySelectorAll('audio,video').forEach(applySink);
            closeMenu();
          });
          menu.appendChild(b);
        }
        item('System default', '');
        list.forEach(function (d, i) {
          item(d.label || ((isMic ? 'Microphone ' : 'Speaker ') + (i + 1)), d.deviceId);
        });
        if (!list.length) {
          var n = document.createElement('div');
          n.textContent = isMic ? 'No microphones found. Allow microphone access and try again.'
                                : 'No speaker list available.';
          n.style.cssText = 'padding:8px 10px;color:#666;font-size:12px;';
          menu.appendChild(n);
        }
        if (isMic) {
          var t = document.createElement('div');
          t.textContent = 'Microphone changes apply the next time a call starts.';
          t.style.cssText = 'padding:6px 10px 2px;color:#666;font-size:12px;';
          menu.appendChild(t);
        }
      });
    }

    micBtn.addEventListener('click', function () { openMenu('mic', micBtn); });
    spkBtn.addEventListener('click', function () { openMenu('spk', spkBtn); });
    document.addEventListener('mousedown', function (e) {
      if (current && !menu.contains(e.target) && e.target !== micBtn && e.target !== spkBtn) closeMenu();
    }, true);
  }

  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', build);
  else build();
})();
"#;

/// Map the short names sent by the page to window resize directions.
fn resize_dir(s: &str) -> Option<tao::window::ResizeDirection> {
    use tao::window::ResizeDirection as R;
    Some(match s {
        "n" => R::North,
        "s" => R::South,
        "e" => R::East,
        "w" => R::West,
        "ne" => R::NorthEast,
        "nw" => R::NorthWest,
        "se" => R::SouthEast,
        "sw" => R::SouthWest,
        _ => return None,
    })
}

// ---------- Update check against GitHub ----------

const UPDATE_REPO: &str = "Ryverwatch/SKOOLchat.for.Windows";
const PS_TLS: &str = "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; $ProgressPreference = 'SilentlyContinue'; ";

/// Build number stamped in by the cloud build (None for local builds, which never check for updates).
fn current_build() -> Option<u32> {
    option_env!("BUILD_NUMBER").and_then(|v| v.parse().ok())
}

fn update_base() -> String {
    format!("https://github.com/{}/releases/download/latest", UPDATE_REPO)
}

fn staged_exe() -> PathBuf {
    data_dir().join("update").join("SKOOLchat-Windows-new.exe")
}

/// Run a PowerShell command without showing a window; returns its output on success.
fn run_powershell(script: &str) -> Option<String> {
    use std::os::windows::process::CommandExt;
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
        .ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        None
    }
}

/// Ask GitHub for the newest build number. Returns it only if it is newer than this app.
fn newer_version_available() -> Option<u32> {
    let current = current_build()?;
    let script = format!(
        "{}$c = (Invoke-WebRequest -UseBasicParsing -Uri '{}/version.txt' -TimeoutSec 15).Content; \
         if ($c -is [byte[]]) {{ [Text.Encoding]::UTF8.GetString($c) }} else {{ $c }}",
        PS_TLS,
        update_base()
    );
    let text = run_powershell(&script)?;
    let remote = text
        .trim_matches(|c: char| !c.is_ascii_digit())
        .parse::<u32>()
        .ok()?;
    if remote > current {
        Some(remote)
    } else {
        None
    }
}

/// Download the newest exe and keep it ready to install. True on success.
fn download_update() -> bool {
    let dir = data_dir().join("update");
    let _ = std::fs::create_dir_all(&dir);
    let tmp = dir.join("download.tmp");
    let script = format!(
        "{}Invoke-WebRequest -UseBasicParsing -Uri '{}/SKOOLchat-Windows.exe' -OutFile '{}' -TimeoutSec 600",
        PS_TLS,
        update_base(),
        tmp.display()
    );
    if run_powershell(&script).is_none() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }

    // Make sure we really downloaded a Windows program.
    let valid = std::fs::read(&tmp)
        .map(|b| b.len() > 1_000_000 && b.starts_with(b"MZ"))
        .unwrap_or(false);
    if !valid {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    std::fs::rename(&tmp, staged_exe()).is_ok()
}

/// Swap in the downloaded update and start the new version. True if the new version was launched.
fn apply_staged_update() -> bool {
    let staged = staged_exe();
    if !staged.exists() {
        return false;
    }
    let Ok(current) = std::env::current_exe() else {
        return false;
    };
    let old = current.with_extension("old");
    let _ = std::fs::remove_file(&old);
    // Windows lets a running program be renamed, just not overwritten.
    if std::fs::rename(&current, &old).is_err() {
        return false;
    }
    if std::fs::copy(&staged, &current).is_err() {
        let _ = std::fs::rename(&old, &current);
        return false;
    }
    let _ = std::fs::remove_file(&staged);
    Command::new(&current).spawn().is_ok()
}

/// Delete the leftover copy of the previous version after an update.
fn cleanup_old_update() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(exe.with_extension("old"));
    }
}

/// Check the connection in the background; show the offline page only if it fails.
fn check_in_background(proxy: tao::event_loop::EventLoopProxy<UserEvent>) {
    std::thread::spawn(move || {
        if !site_reachable() {
            let _ = proxy.send_event(UserEvent::ShowOffline);
        }
    });
}

fn main() {
    cleanup_old_update();

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let ipc_proxy = proxy.clone();

    // Start hidden so the user never sees an empty white window while things load.
    // The build number is stamped in by the cloud build so you can tell which version is running.
    let title = format!(
        "{} (build {})",
        APP_NAME,
        option_env!("BUILD_NUMBER").unwrap_or("local")
    );

    let window = WindowBuilder::new()
        .with_title(title)
        .with_maximized(true)
        .with_resizable(true)
        .with_visible(false)
        .with_decorations(false)
        .with_window_icon(window_icon())
        .with_min_inner_size(tao::dpi::LogicalSize::new(480.0, 360.0))
        .build(&event_loop)
        .expect("Failed to create window");

    let mut context = WebContext::new(Some(data_dir()));

    // Load the site immediately (no blocking network check before startup).
    let webview = WebViewBuilder::with_web_context(&mut context)
        .with_url(SITE_URL)
        .with_background_color((255, 255, 255, 255))
        .with_navigation_handler(|url: String| {
            if is_internal(&url) {
                true
            } else {
                open_in_default_browser(&url);
                false
            }
        })
        .with_new_window_req_handler(|url: String| {
            // Never open a second app window: send it to the default browser.
            open_in_default_browser(&url);
            false
        })
        .with_initialization_script(LINK_SCRIPT)
        .with_initialization_script(DEVICE_SCRIPT)
        .with_ipc_handler(move |req| {
            let body = req.body();
            if body == "retry" {
                let _ = ipc_proxy.send_event(UserEvent::Retry);
            } else if let Some(url) = body.strip_prefix("open:") {
                open_in_default_browser(url);
            } else if let Some(cmd) = body.strip_prefix("win:") {
                let _ = ipc_proxy.send_event(UserEvent::WinCmd(cmd.to_string()));
            }
        })
        .build(&window)
        .expect(
            "Failed to start WebView2. Install the WebView2 Runtime from \
             https://developer.microsoft.com/microsoft-edge/webview2/",
        );

    window.set_visible(true);
    window.set_maximized(true);

    // Connection check runs in parallel while the page loads.
    check_in_background(proxy.clone());

    // Look for a new version on GitHub a few seconds after the app opens.
    let update_proxy = proxy.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(5));
        if let Some(v) = newer_version_available() {
            let _ = update_proxy.send_event(UserEvent::UpdateAvailable(v));
        }
    });
    let mut update_version: Option<u32> = None;
    let mut update_dismissed = false;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::UserEvent(UserEvent::Retry) => {
                let _ = webview.load_url(SITE_URL);
                check_in_background(proxy.clone());
            }
            Event::UserEvent(UserEvent::WinCmd(cmd)) => match cmd.as_str() {
                "min" => window.set_minimized(true),
                "max" => window.set_maximized(!window.is_maximized()),
                "close" => *control_flow = ControlFlow::Exit,
                "drag" => {
                    let _ = window.drag_window();
                }
                "barready" => {
                    if update_version.is_some() && !update_dismissed {
                        let _ = webview
                            .evaluate_script("window.skcShowUpdate && window.skcShowUpdate();");
                    }
                }
                "dismiss" => update_dismissed = true,
                "autoupdate" => {
                    let p = proxy.clone();
                    std::thread::spawn(move || {
                        let ok = download_update();
                        let _ = p.send_event(UserEvent::UpdateDownloaded(ok));
                    });
                }
                c if c.starts_with("resize:") => {
                    if let Some(d) = resize_dir(&c[7..]) {
                        let _ = window.drag_resize_window(d);
                    }
                }
                _ => {}
            },
            Event::UserEvent(UserEvent::UpdateAvailable(v)) => {
                update_version = Some(v);
                if !update_dismissed {
                    let _ =
                        webview.evaluate_script("window.skcShowUpdate && window.skcShowUpdate();");
                }
            }
            Event::UserEvent(UserEvent::UpdateDownloaded(ok)) => {
                if ok && apply_staged_update() {
                    *control_flow = ControlFlow::Exit;
                } else {
                    let _ = webview.evaluate_script(
                        "window.skcUpdateMsg && window.skcUpdateMsg('Could not download the update. Please use the GitHub page instead.');",
                    );
                }
            }
            Event::UserEvent(UserEvent::ShowOffline) => {
                let _ = webview.load_html(OFFLINE_HTML);
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *control_flow = ControlFlow::Exit,
            _ => {}
        }
    });
}
