//! A local, independent WebView2 window. Only the listed links leave the app.
use super::platform;
use std::sync::{Mutex, TryLockError};
use tauri::{
    AppHandle, LogicalSize, Manager, Url, WebviewUrl, WebviewWindowBuilder,
    webview::NewWindowResponse,
};

pub(super) const WINDOW: &str = "sponsor";
const PAGE: &str = "sponsor/index.html";
const LINKS: [&str; 6] = [
    "https://ko-fi.com/bigtiger12688",
    "https://github.com/BigTiger12688",
    "https://github.com/BigTiger12688/BatteryHub",
    "https://bigtiger12688.github.io/BatteryHub/",
    "https://bigtiger12688.github.io/BatteryHub/zh/",
    "https://bigtiger12688.github.io/BatteryHub/en/",
];

fn local_page(url: &Url) -> bool {
    // A fragment can change without leaving this document.
    let page = url.as_str().split('#').next().unwrap_or_default();
    let Some(base) = page.strip_suffix(PAGE) else {
        return false;
    };
    matches!(
        base,
        "http://tauri.localhost/" | "https://tauri.localhost/" | "tauri://localhost/"
    ) || (tauri::is_dev() && base == "http://localhost:1420/")
}

fn destination(url: &Url) -> Option<&'static str> {
    LINKS.into_iter().find(|link| *link == url.as_str())
}

fn open_external(url: &Url) {
    if let Some(link) = destination(url) {
        tauri::async_runtime::spawn_blocking(move || platform::open_page(link));
    }
}

fn language(locale: &str) -> (&'static str, &'static str) {
    let title =
        batteryhub::localize::translate(locale, "给 BatteryHub 捐赠", "Donate to BatteryHub");
    // The linked donation page has separate domestic and international versions.
    (title, if locale == "zh-CN" { "zh-CN" } else { "en" })
}

pub(super) fn language_changed(app: &AppHandle, locale: &str) {
    if let Some(window) = app.get_webview_window(WINDOW) {
        let (title, lang) = language(locale);
        let _ = window.set_title(title);
        // Only the two fixed language tags returned by language() reach the page.
        let _ = window.eval(format!(
            "window.__BATTERYHUB_SPONSOR_LANG__ = '{lang}'; window.dispatchEvent(new Event('batteryhub-language'));"
        ));
    }
}

// Always called on a blocking worker. Never wait on another WebView2 creation.
pub(super) fn show(app: &AppHandle, locale: &str) -> tauri::Result<()> {
    static OPENING: Mutex<()> = Mutex::new(());
    let _guard = match OPENING.try_lock() {
        Ok(guard) => guard,
        Err(TryLockError::WouldBlock) => return Ok(()),
        Err(TryLockError::Poisoned(error)) => error.into_inner(),
    };
    if let Some(window) = app.get_webview_window(WINDOW) {
        window.show()?;
        if window.is_minimized()? {
            window.unminimize()?;
        }
        return window.set_focus();
    }
    let (title, lang) = language(locale);
    WebviewWindowBuilder::new(app, WINDOW, WebviewUrl::App(PAGE.into()))
        .title(title)
        .inner_size(1200., 760.)
        .prevent_overflow_with_margin(LogicalSize::new(32., 32.))
        .center()
        .initialization_script(format!("window.__BATTERYHUB_SPONSOR_LANG__ = '{lang}';"))
        .on_navigation(|url| {
            if local_page(url) {
                return true;
            }
            open_external(url);
            false
        })
        .on_new_window(|url, _| {
            open_external(&url);
            NewWindowResponse::Deny
        })
        .build()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_simplified_chinese_defaults_to_the_domestic_page() {
        assert_eq!(language("zh-CN").1, "zh-CN");
        assert_ne!(language("ja").0, language("en").0);
        for locale in ["zh-TW", "zh-HK", "zh", "en", "ja", "de"] {
            assert_eq!(language(locale).1, "en");
        }
    }

    #[test]
    fn close_destroys_only_the_standalone_window() {
        assert!(!super::super::intercept_close(WINDOW));
        for label in ["main", "battery-alert"] {
            assert!(super::super::intercept_close(label));
        }
    }

    #[test]
    fn only_the_local_page_can_navigate_in_place() {
        for base in [
            "http://tauri.localhost/",
            "https://tauri.localhost/",
            "tauri://localhost/",
        ] {
            let url = Url::parse(&format!("{base}{PAGE}#details")).unwrap();
            assert!(local_page(&url));
            assert_eq!(destination(&url), None);
        }
        let dev = Url::parse("http://localhost:1420/sponsor/index.html").unwrap();
        assert_eq!(local_page(&dev), tauri::is_dev());
    }

    #[test]
    fn only_fixed_destinations_can_open_in_the_browser() {
        for link in LINKS {
            let url = Url::parse(link).unwrap();
            assert_eq!(destination(&url), Some(link));
            assert!(!local_page(&url));
        }
        for link in [
            "https://ko-fi.com/bigtiger12688?redirect=other",
            "https://github.com/BigTiger12688/BatteryHub/issues",
            "https://github.com.example.org/BigTiger12688",
            "http://ko-fi.com/bigtiger12688",
            "http://tauri.localhost/index.html",
            "https://example.org/sponsor/index.html",
            "file:///sponsor/index.html",
            "about:blank",
        ] {
            let url = Url::parse(link).unwrap();
            assert_eq!(destination(&url), None);
            assert!(!local_page(&url));
        }
    }
}
