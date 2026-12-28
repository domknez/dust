//! "Log in with Deezer": a helper process (`dust --login`) shows deezer.com's own
//! login page in the OS webview and prints the session's `arl` cookie once the user
//! is signed in. Running it out-of-process keeps the webview out of the player's
//! memory and gives it its own main thread / event loop, as macOS requires.

use std::process::{Command, Stdio};

pub const ARG: &str = "--login";
#[cfg(not(windows))]
const SAFARI_UA: &str =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Safari/605.1.15";
const PREFIX: &str = "arl=";
const OPEN_FAILED: i32 = 2;

/// Spawn the login window and block until the user signs in or closes it.
pub fn obtain_arl() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let out =
        Command::new(exe).arg(ARG).stdin(Stdio::null()).stderr(Stdio::inherit()).output().map_err(|e| format!("login window: {e}"))?;
    let arl = String::from_utf8_lossy(&out.stdout)
        .lines()
        .find_map(|l| l.strip_prefix(PREFIX))
        .map(|arl| arl.trim().to_string())
        .filter(|arl| !arl.is_empty());
    match arl {
        Some(arl) => Ok(arl),
        None if out.status.success() => Err("Login window closed".into()),
        None if out.status.code() == Some(OPEN_FAILED) => {
            Err("Couldn’t open the Deezer login window. Try “Paste ARL cookie instead”.".into())
        }
        None => Err(format!("The login window stopped unexpectedly ({})", out.status)),
    }
}

/// Whether a cookie of `domain` is deezer.com's own (".deezer.com" or a part of
/// it), not merely a name ending the same way ("notdeezer.com").
fn is_deezer_domain(domain: &str) -> bool {
    let domain = domain.trim_start_matches('.');
    domain == "deezer.com" || domain.ends_with(".deezer.com")
}

/// Even in private mode WebView2 needs a writable data folder. Its default
/// is next to the executable, which fails under Program Files.
#[cfg(windows)]
fn login_context(local_app_data: Option<std::ffi::OsString>) -> wry::WebContext {
    let base = local_app_data.map(std::path::PathBuf::from).filter(|dir| dir.is_absolute()).unwrap_or_else(std::env::temp_dir);
    wry::WebContext::new(Some(base.join("dust").join("WebView2")))
}

/// Entry point of the helper process.
pub fn run_window() {
    if let Err(e) = open_window() {
        eprintln!("dust: login window: {e}");
        std::process::exit(OPEN_FAILED);
    }
}

fn open_window() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::Write;
    use std::time::{Duration, Instant};
    use tao::dpi::LogicalSize;
    use tao::event::{Event, StartCause, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoop};
    use tao::window::WindowBuilder;
    use wry::WebViewBuilder;

    const URL: &str = "https://www.deezer.com/login";
    const POLL: Duration = Duration::from_millis(500);

    let event_loop = EventLoop::new();
    let window = WindowBuilder::new().with_title("Log in to Deezer").with_inner_size(LogicalSize::new(480.0, 760.0)).build(&event_loop)?;
    #[cfg(windows)]
    let mut context = login_context(std::env::var_os("LOCALAPPDATA"));
    #[cfg(windows)]
    let builder = WebViewBuilder::new_with_web_context(&mut context);
    // Embedded WebKit omits "Version/.. Safari/.." from its user agent and Deezer's web
    // app then refuses to run ("browser not supported"). Present as the Safari it is.
    // WebView2 on Windows already sends a full Edge user agent.
    #[cfg(not(windows))]
    let builder = WebViewBuilder::new().with_user_agent(SAFARI_UA);
    // Incognito: the session lives only in dust's keychain entry, not in a webview profile.
    let builder = builder.with_url(URL).with_incognito(true);
    #[cfg(not(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd")))]
    let webview = builder.build(&window)?;
    #[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd"))]
    let webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        builder.build_gtk(window.default_vbox().ok_or("missing GTK container")?)?
    };

    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::WaitUntil(Instant::now() + POLL);
        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *flow = ControlFlow::Exit,
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) => {
                // Not cookies_for_url(): it wants an exact domain match, but arl lives on
                // ".deezer.com" while the page is www.deezer.com.
                let cookies = webview.cookies().unwrap_or_default();
                let is_deezer = |c: &wry::cookie::Cookie| c.domain().is_some_and(is_deezer_domain);
                if let Some(arl) = cookies.iter().find(|c| c.name() == "arl" && !c.value().is_empty() && is_deezer(c)) {
                    let mut out = std::io::stdout().lock();
                    let _ = writeln!(out, "{PREFIX}{}", arl.value());
                    let _ = out.flush();
                    std::process::exit(0);
                }
            }
            _ => {}
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn webview_data_is_under_local_app_data() {
        use std::path::Path;

        let context = login_context(Some(r"C:\Local App Data".into()));
        assert_eq!(context.data_directory(), Some(Path::new(r"C:\Local App Data\dust\WebView2")));
        for missing in [None, Some("".into()), Some("relative".into())] {
            let context = login_context(missing);
            assert_eq!(context.data_directory(), Some(std::env::temp_dir().join("dust/WebView2").as_path()));
        }
    }

    #[test]
    fn only_deezer_s_own_cookies() {
        assert!(is_deezer_domain(".deezer.com"));
        assert!(is_deezer_domain("www.deezer.com"));
        assert!(!is_deezer_domain("notdeezer.com"));
        assert!(!is_deezer_domain("deezer.com.evil.example"));
    }
}
