//! Search the public site in a separate webview with no local capability grants.
use crate::commands::app::open_in_system;
use tauri::{webview::NewWindowResponse, AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use url::Url;

const WINDOW: &str = "gequhai-search";
const ERROR: &str = "online.gequhaiError";

fn search_url(query: &str) -> Result<Url, String> {
    let query = query.trim();
    if query.is_empty() || query.chars().count() > 128 || query.chars().any(char::is_control) {
        return Err("online.queryError".into());
    }
    let mut url = Url::parse("https://www.gequhai.com/search").unwrap();
    url.query_pairs_mut().append_pair("s", query);
    Ok(url)
}

fn site(url: &Url) -> bool {
    url.scheme() == "https"
        && matches!(url.host_str(), Some("gequhai.com" | "www.gequhai.com"))
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
}
fn song(url: &Url) -> bool {
    site(url)
        && url
            .path()
            .trim_end_matches('/')
            .strip_prefix("/play/")
            .is_some_and(|id| !id.is_empty() && id.bytes().all(|c| c.is_ascii_digit()))
}
fn results(url: &Url) -> bool {
    site(url)
        && (matches!(url.path(), "/" | "/search" | "/search/") || url.path().starts_with("/s/"))
}

#[tauri::command(async)]
pub fn gequhai_search(
    app: AppHandle,
    query: String,
    browser: bool,
    chinese: bool,
) -> Result<(), String> {
    let url = search_url(&query)?;
    if browser {
        return open_in_system(url.as_str()).map_err(|_| ERROR.into());
    }
    let title = if chinese {
        "歌曲海搜索"
    } else {
        "Gequhai search"
    };
    if let Some(window) = app.get_webview_window(WINDOW) {
        window.navigate(url).map_err(|_| ERROR)?;
        window.set_title(title).map_err(|_| ERROR)?;
        window.unminimize().map_err(|_| ERROR)?;
        return window.set_focus().map_err(|_| ERROR.into());
    }
    WebviewWindowBuilder::new(&app, WINDOW, WebviewUrl::External(url))
        .title(title)
        .inner_size(960., 720.)
        .on_navigation(|url| {
            if song(url) {
                return open_in_system(url.as_str()).is_err();
            }
            results(url)
        })
        .on_new_window(|url, _| {
            if song(&url) || results(&url) {
                let _ = open_in_system(url.as_str());
            }
            NewWindowResponse::Deny
        })
        .on_download(|_, _| false)
        .build()
        .map(|_| ())
        .map_err(|_| ERROR.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encodes_one_search_value() {
        let url = search_url(" 戴佩妮 & love#1 ").unwrap();
        assert!(results(&url));
        assert_eq!(url.query_pairs().count(), 1);
        assert_eq!(url.query_pairs().next().unwrap().1, "戴佩妮 & love#1");
        assert!(search_url("  ").is_err());
    }
    #[test]
    fn open_only_original_song_pages() {
        assert!(song(
            &Url::parse("https://www.gequhai.com/play/4776354").unwrap()
        ));
        for s in [
            "https://evil.example/play/123",
            "http://www.gequhai.com/play/123",
            "https://www.gequhai.com/play/123/file.mp3",
            "https://www.gequhai.com/play/",
            "https://www.gequhai.com:8000/play/123",
            "https://foo@www.gequhai.com/play/123",
        ] {
            assert!(!song(&Url::parse(s).unwrap()));
        }
    }
}
