//! Jamendo v3. Only the service can supply a download URL.
use crate::{commands::library::start_scan, state::AppState};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    path::Path,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use url::Url;

const NETWORK: &str = "online.network";
const DENIED: &str = "online.denied";
const FILE: &str = "online.file";
const LIMIT: u64 = 512 * 1024 * 1024;

#[derive(Deserialize)]
struct Track {
    id: String,
    name: String,
    artist_name: String,
    #[serde(default)]
    audio: String,
    #[serde(default)]
    audiodownload: String,
    #[serde(default)]
    audiodownload_allowed: bool,
    #[serde(default)]
    license_ccurl: String,
}
#[derive(Serialize)]
pub struct Hit {
    id: String,
    name: String,
    artist: String,
    preview: Option<String>,
    allowed: bool,
    license: String,
}
#[derive(Deserialize)]
struct Page {
    headers: Headers,
    results: Vec<Track>,
}
#[derive(Deserialize)]
struct Headers {
    #[serde(default)]
    code: i64,
    status: String,
}

fn media_url(s: &str) -> Option<Url> {
    let u = Url::parse(s).ok()?;
    (u.scheme() == "https"
        && u.host_str()?.ends_with(".jamendo.com")
        && u.username().is_empty()
        && u.password().is_none()
        && u.port().is_none())
    .then_some(u)
}
impl Track {
    fn download(&self) -> Option<Url> {
        self.audiodownload_allowed
            .then(|| media_url(&self.audiodownload))
            .flatten()
    }
}
fn http() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(30))
        .build()
}
fn tracks(client: &str, key: &str, value: &str, format: &str) -> Result<Vec<Track>, String> {
    if client.is_empty()
        || client.len() > 128
        || !client
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
    {
        return Err("online.clientError".into());
    }
    let res = http()
        .get("https://api.jamendo.com/v3.0/tracks/")
        .query("client_id", client)
        .query(key, value)
        .query("limit", "50")
        .query("format", "json")
        .query("type", "single albumtrack")
        .query("audiodlformat", format)
        .call()
        .map_err(|_| NETWORK)?;
    let page: Page =
        serde_json::from_reader(res.into_reader().take(2_000_000)).map_err(|_| NETWORK)?;
    if page.headers.code == 5 {
        return Err("online.clientError".into());
    }
    if page.headers.status != "success" {
        return Err(NETWORK.into());
    }
    Ok(page.results)
}

#[tauri::command(async)]
pub fn jamendo_search(client: String, mode: String, query: String) -> Result<Vec<Hit>, String> {
    let query = query.trim();
    let key = match mode.as_str() {
        "title" => "namesearch",
        "artist" => "artist_name",
        _ => return Err(NETWORK.into()),
    };
    if query.is_empty() || query.len() > 512 {
        return Err("online.queryError".into());
    }
    Ok(tracks(&client, key, query, "mp32")?
        .into_iter()
        .filter(|x| valid_id(&x.id))
        .map(|x| Hit {
            allowed: x.download().is_some(),
            preview: media_url(&x.audio).map(Into::into),
            id: x.id,
            name: x.name,
            artist: x.artist_name,
            license: x.license_ccurl,
        })
        .collect())
}
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit())
}

fn fetch(mut url: Url) -> Result<ureq::Response, String> {
    let agent = http();
    for _ in 0..6 {
        let res = agent.get(url.as_str()).call().map_err(|_| NETWORK)?;
        if res.status() == 200 {
            return Ok(res);
        }
        if ![301, 302, 303, 307, 308].contains(&res.status()) {
            break;
        }
        let next = url
            .join(res.header("Location").ok_or(NETWORK)?)
            .map_err(|_| NETWORK)?;
        url = media_url(next.as_str()).ok_or(NETWORK)?;
    }
    Err(NETWORK.into())
}
#[derive(Clone, Serialize)]
struct Progress<'a> {
    id: &'a str,
    format: &'a str,
    bytes: u64,
    total: Option<u64>,
}

fn save_audio(
    mut input: impl Read,
    dir: &Path,
    dest: &Path,
    ext: &str,
    total: Option<u64>,
    mut progress: impl FnMut(u64),
) -> Result<(), String> {
    if total.is_some_and(|n| n > LIMIT) {
        return Err(FILE.into());
    }
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|_| FILE)?;
    let mut header = [0; 4];
    input.read_exact(&mut header).map_err(|_| NETWORK)?;
    let valid = match ext {
        "flac" => &header == b"fLaC",
        "mp3" => header.starts_with(b"ID3") || (header[0] == 0xff && header[1] & 0xe0 == 0xe0),
        _ => false,
    };
    if !valid {
        return Err("online.formatError".into());
    }
    tmp.write_all(&header).map_err(|_| FILE)?;
    let mut bytes = 4;
    let mut buf = [0; 65536];
    loop {
        let n = input.read(&mut buf).map_err(|_| NETWORK)?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        if bytes > LIMIT {
            return Err(FILE.into());
        }
        tmp.write_all(&buf[..n]).map_err(|_| FILE)?;
        progress(bytes);
    }
    if bytes == 4 || total.is_some_and(|n| n != bytes) {
        return Err(NETWORK.into());
    }
    tmp.as_file().sync_all().map_err(|_| FILE)?;
    match tmp.persist_noclobber(dest) {
        Ok(_) => Ok(()),
        Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(_) => Err(FILE.into()),
    }
}
fn label(s: &str) -> String {
    s.chars()
        .take(26)
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect()
}
#[tauri::command(async)]
pub fn jamendo_download(
    app: AppHandle,
    client: String,
    id: String,
    format: String,
) -> Result<(), String> {
    let fmt = match format.as_str() {
        "mp3" => "mp32",
        "flac" => "flac",
        _ => return Err(DENIED.into()),
    };
    if !valid_id(&id) {
        return Err(DENIED.into());
    }
    let track = tracks(&client, "id", &id, fmt)?
        .into_iter()
        .find(|t| t.id == id)
        .ok_or(DENIED)?;
    let url = track.download().ok_or(DENIED)?;
    let dir = app
        .path()
        .audio_dir()
        .map_err(|_| FILE)?
        .join("Linger")
        .join("Jamendo");
    std::fs::create_dir_all(&dir).map_err(|_| FILE)?;
    let dest = dir.join(format!(
        "{} - {} - {}.{}",
        id,
        label(&track.artist_name),
        label(&track.name),
        format
    ));
    if !dest.is_file() {
        let response = fetch(url)?;
        let total = response
            .header("Content-Length")
            .and_then(|v| v.parse().ok());
        let mut last = Instant::now();
        save_audio(
            response.into_reader(),
            &dir,
            &dest,
            &format,
            total,
            |bytes| {
                if last.elapsed() >= Duration::from_millis(150) || total == Some(bytes) {
                    let _ = app.emit_to(
                        "main",
                        "jamendo-progress",
                        Progress {
                            id: &id,
                            format: &format,
                            bytes,
                            total,
                        },
                    );
                    last = Instant::now();
                }
            },
        )?;
    }
    let roots = app.state::<AppState>().db().roots().map_err(|_| FILE)?;
    let root = match roots.iter().find(|r| dir.starts_with(&r.path)) {
        Some(r) => r.id,
        None => {
            app.state::<AppState>()
                .db()
                .add_root(&dir.to_string_lossy())
                .map_err(|_| FILE)?
                .id
        }
    };
    start_scan(Some(root), app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn permission_and_valid_url_are_both_required() {
        let mut t: Track = serde_json::from_str(r#"{"id":"1","name":"N","artist_name":"A","audiodownload":"https://storage.jamendo.com/download"}"#).unwrap();
        assert!(t.download().is_none());
        t.audiodownload_allowed = true;
        assert!(t.download().is_some());
        for url in [
            "",
            "http://storage.jamendo.com/x",
            "https://jamendo.com.evil.test",
            "https://evil.test@storage.jamendo.com/x",
        ] {
            t.audiodownload = url.into();
            assert!(t.download().is_none());
        }
    }
    #[test]
    fn atomic_format_checked_and_length_checked() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("song.flac");
        for (body, len) in [(b"<html>".as_slice(), None), (b"fLaCab", Some(10))] {
            assert!(save_audio(body, dir.path(), &dest, "flac", len, |_| {}).is_err());
            assert_eq!(dir.path().read_dir().unwrap().count(), 0);
        }
        save_audio(&b"fLaCbody"[..], dir.path(), &dest, "flac", Some(8), |_| {}).unwrap();
        save_audio(&b"fLaCnew"[..], dir.path(), &dest, "flac", None, |_| {}).unwrap();
        assert_eq!(std::fs::read(dest).unwrap(), b"fLaCbody");
    }
}
