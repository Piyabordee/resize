//! Update check and download via GitHub Releases (WinHTTP, no extra HTTP/TLS crates).

use std::ffi::c_void;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

use serde_json::Value;
use sha2::{Digest, Sha256};

use windows_sys::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_NO_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetTimeouts,
};

pub const UPDATE_REPO: &str = "borncode-app/discord-video-compressor";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub msi_url: String,
    pub sha256: String,
    pub size: u64,
}

pub fn github_latest_release_url() -> String {
    format!("https://api.github.com/repos/{UPDATE_REPO}/releases/latest")
}

/// Checks the newest GitHub release once; returns `Some` only when it is newer.
pub fn check_for_update(current_version: &str) -> Option<UpdateInfo> {
    let feed =
        std::env::var("BORNCOMPRESS_UPDATE_FEED").unwrap_or_else(|_| github_latest_release_url());
    check_for_update_from_url(&feed, current_version)
}

pub fn check_for_update_from_url(api_url: &str, current_version: &str) -> Option<UpdateInfo> {
    let body = http_get_string(api_url, 512 * 1024).ok()?;
    let value: Value = serde_json::from_str(&body).ok()?;
    if value.get("draft").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    if value.get("prerelease").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let tag = value.get("tag_name")?.as_str()?;
    if !is_newer_version(tag, current_version) {
        return None;
    }
    let assets = value.get("assets")?.as_array()?;

    let manifest_url = assets
        .iter()
        .find(|asset| asset.get("name").and_then(Value::as_str) == Some("latest.json"))
        .and_then(|asset| asset.get("browser_download_url"))
        .and_then(Value::as_str);
    if let Some(manifest_url) = manifest_url
        && let Ok(manifest_body) = http_get_string(manifest_url, 128 * 1024)
        && let Some(info) = parse_manifest(&manifest_body)
        && is_newer_version(&info.version, current_version)
    {
        return Some(info);
    }

    // Fallback for releases without latest.json: tag + any .msi asset, no checksum.
    let msi = assets.iter().find(|asset| {
        asset
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|name| name.to_ascii_lowercase().ends_with(".msi"))
    })?;
    let msi_url = msi.get("browser_download_url")?.as_str()?.to_string();
    let size = msi.get("size").and_then(Value::as_u64).unwrap_or(0);
    Some(UpdateInfo {
        version: normalize_version(tag),
        msi_url,
        sha256: String::new(),
        size,
    })
}

pub fn parse_manifest(json: &str) -> Option<UpdateInfo> {
    let value: Value = serde_json::from_str(json).ok()?;
    let version = normalize_version(value.get("version")?.as_str()?);
    let msi_url = value.get("msi_url")?.as_str()?.to_string();
    let sha256 = value
        .get("sha256")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    let size = value.get("size").and_then(Value::as_u64).unwrap_or(0);
    if version.is_empty() || msi_url.is_empty() {
        return None;
    }
    Some(UpdateInfo {
        version,
        msi_url,
        sha256,
        size,
    })
}

pub fn normalize_version(text: &str) -> String {
    text.trim().trim_start_matches(['v', 'V']).to_string()
}

pub fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let normalized = normalize_version(text);
    let core = normalized.split(['-', '+']).next()?;
    let parts: Vec<&str> = core.split('.').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return None;
    }
    let major = parts[0].parse().ok()?;
    let minor = parts[1].parse().ok()?;
    let patch = if parts.len() == 3 {
        parts[2].parse().ok()?
    } else {
        0
    };
    Some((major, minor, patch))
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    }
}

/// Downloads the MSI to `dest`, verifies SHA-256 when provided, and reports 0–100.
pub fn download_update(
    info: &UpdateInfo,
    dest: &Path,
    mut on_progress: impl FnMut(u32),
) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let file_name = dest
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "update.msi".to_string());
    let part = dest.with_file_name(format!("{file_name}.part"));
    let _ = fs::remove_file(&part);

    let result = download_to_file(info, &part, &mut on_progress);
    match result {
        Ok(()) => {
            if dest.exists() {
                let _ = fs::remove_file(dest);
            }
            fs::rename(&part, dest).map_err(|error| {
                let _ = fs::remove_file(&part);
                error.to_string()
            })
        }
        Err(error) => {
            let _ = fs::remove_file(&part);
            Err(error)
        }
    }
}

fn download_to_file(
    info: &UpdateInfo,
    part: &Path,
    on_progress: &mut impl FnMut(u32),
) -> Result<(), String> {
    let parsed = ParsedUrl::parse(&info.msi_url).ok_or("Invalid update URL")?;
    let handles = open_request(&parsed, "application/octet-stream")?;
    let response = Handles::new(handles);
    let file = File::create(part).map_err(|error| error.to_string())?;
    let mut writer = BufWriter::new(file);
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut last_percent = u32::MAX;
    let mut buffer = [0u8; 32 * 1024];
    loop {
        let read = read_chunk(response.request.0, &mut buffer)?;
        if read == 0 {
            break;
        }
        writer
            .write_all(&buffer[..read])
            .map_err(|error| error.to_string())?;
        hasher.update(&buffer[..read]);
        downloaded += read as u64;
        if let Some(percent) = downloaded.saturating_mul(100).checked_div(info.size) {
            let percent = percent.min(100) as u32;
            if percent != last_percent {
                last_percent = percent;
                on_progress(percent);
            }
        }
    }
    writer.flush().map_err(|error| error.to_string())?;
    if info.size > 0 && downloaded != info.size {
        return Err(format!(
            "Download incomplete ({downloaded} of {} bytes)",
            info.size
        ));
    }
    let digest = format!("{:x}", hasher.finalize());
    if !info.sha256.is_empty() && !digest.eq_ignore_ascii_case(&info.sha256) {
        return Err("Checksum mismatch".to_string());
    }
    Ok(())
}

/// Launches the downloaded MSI (per-machine install; Windows shows the elevation prompt).
pub fn install_update(msi_path: &Path) -> Result<(), String> {
    let mut command = Command::new("msiexec.exe");
    command
        .arg("/i")
        .arg(msi_path)
        .args(["/passive", "/norestart"])
        .creation_flags(CREATE_NO_WINDOW);
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

// ---------------------------------------------------------------------------
// WinHTTP helpers
// ---------------------------------------------------------------------------

struct ParsedUrl {
    secure: bool,
    host: String,
    port: u16,
    path: String,
}

impl ParsedUrl {
    fn parse(url: &str) -> Option<Self> {
        let (secure, rest) = if let Some(rest) = url.strip_prefix("https://") {
            (true, rest)
        } else {
            let rest = url.strip_prefix("http://")?;
            (false, rest)
        };
        let (host_port, path) = match rest.find('/') {
            Some(index) => (&rest[..index], &rest[index..]),
            None => (rest, "/"),
        };
        let (host, port) = match host_port.rsplit_once(':') {
            Some((host, port)) if port.chars().all(|c| c.is_ascii_digit()) => {
                (host, port.parse::<u16>().ok()?)
            }
            _ => (host_port, if secure { 443 } else { 80 }),
        };
        if host.is_empty() {
            return None;
        }
        Some(Self {
            secure,
            host: host.to_string(),
            port,
            path: path.to_string(),
        })
    }

    fn is_local(&self) -> bool {
        self.host.eq_ignore_ascii_case("localhost") || self.host == "127.0.0.1"
    }
}

struct InternetHandle(*mut c_void);

impl Drop for InternetHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}

struct Handles {
    // Fields drop in declaration order: request before connect before session.
    request: InternetHandle,
    _connect: InternetHandle,
    _session: InternetHandle,
}

impl Handles {
    fn new((session, connect, request): (InternetHandle, InternetHandle, InternetHandle)) -> Self {
        Self {
            request,
            _connect: connect,
            _session: session,
        }
    }
}

fn open_request(
    parsed: &ParsedUrl,
    accept: &str,
) -> Result<(InternetHandle, InternetHandle, InternetHandle), String> {
    let agent = wide(&format!("BornCompress/{}", env!("CARGO_PKG_VERSION")));
    let access_type = if parsed.is_local() {
        WINHTTP_ACCESS_TYPE_NO_PROXY
    } else {
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY
    };
    let session = InternetHandle(unsafe {
        WinHttpOpen(
            agent.as_ptr(),
            access_type,
            std::ptr::null(),
            std::ptr::null(),
            0,
        )
    });
    if session.0.is_null() {
        return Err("WinHttpOpen failed".to_string());
    }
    unsafe {
        WinHttpSetTimeouts(session.0, 5000, 5000, 5000, 10_000);
    }
    let host = wide(&parsed.host);
    let connect =
        InternetHandle(unsafe { WinHttpConnect(session.0, host.as_ptr(), parsed.port, 0) });
    if connect.0.is_null() {
        return Err("WinHttpConnect failed".to_string());
    }
    let verb = wide("GET");
    let path = wide(&parsed.path);
    let flags = if parsed.secure {
        WINHTTP_FLAG_SECURE
    } else {
        0
    };
    let request = InternetHandle(unsafe {
        WinHttpOpenRequest(
            connect.0,
            verb.as_ptr(),
            path.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            flags,
        )
    });
    if request.0.is_null() {
        return Err("WinHttpOpenRequest failed".to_string());
    }
    let headers = wide(&format!(
        "Accept: {accept}\r\nUser-Agent: BornCompress/{}\r\n",
        env!("CARGO_PKG_VERSION")
    ));
    let sent = unsafe {
        WinHttpSendRequest(
            request.0,
            headers.as_ptr(),
            u32::MAX,
            std::ptr::null(),
            0,
            0,
            0,
        )
    };
    if sent == 0 {
        return Err("WinHttpSendRequest failed".to_string());
    }
    let received = unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) };
    if received == 0 {
        return Err("WinHttpReceiveResponse failed".to_string());
    }
    let mut status: u32 = 0;
    let mut length = std::mem::size_of::<u32>() as u32;
    let ok = unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            (&mut status as *mut u32).cast(),
            &mut length,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err("WinHttpQueryHeaders failed".to_string());
    }
    if status != 200 {
        return Err(format!("HTTP {status}"));
    }
    Ok((session, connect, request))
}

fn read_chunk(request: *mut c_void, buffer: &mut [u8]) -> Result<usize, String> {
    let mut read: u32 = 0;
    let ok = unsafe {
        WinHttpReadData(
            request,
            buffer.as_mut_ptr().cast(),
            buffer.len() as u32,
            &mut read,
        )
    };
    if ok == 0 {
        return Err("WinHttpReadData failed".to_string());
    }
    Ok(read as usize)
}

fn http_get_string(url: &str, max_bytes: usize) -> Result<String, String> {
    let parsed = ParsedUrl::parse(url).ok_or("Invalid URL")?;
    let handles = open_request(&parsed, "application/vnd.github+json")?;
    let response = Handles::new(handles);
    let mut body = Vec::new();
    let mut buffer = [0u8; 16 * 1024];
    loop {
        let read = read_chunk(response.request.0, &mut buffer)?;
        if read == 0 {
            break;
        }
        body.extend_from_slice(&buffer[..read]);
        if body.len() > max_bytes {
            return Err("Response too large".to_string());
        }
    }
    String::from_utf8(body).map_err(|error| error.to_string())
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;

    #[test]
    fn parses_and_compares_versions() {
        assert_eq!(parse_version("v1.4.0"), Some((1, 4, 0)));
        assert_eq!(parse_version("1.5"), Some((1, 5, 0)));
        assert_eq!(parse_version("v2.0.1-beta"), Some((2, 0, 1)));
        assert_eq!(parse_version("invalid"), None);
        assert!(is_newer_version("v1.5.0", "1.4.0"));
        assert!(!is_newer_version("v1.4.0", "1.4.0"));
        assert!(!is_newer_version("v1.3.9", "1.4.0"));
        assert!(!is_newer_version("garbage", "1.4.0"));
    }

    #[test]
    fn parses_manifest_and_rejects_incomplete() {
        let info = parse_manifest(
            r#"{"version":"v1.5.0","msi_url":"https://example.test/BornCompress-Setup.msi","sha256":"ABCD","size":42}"#,
        )
        .unwrap();
        assert_eq!(info.version, "1.5.0");
        assert_eq!(info.sha256, "abcd");
        assert_eq!(info.size, 42);
        assert!(parse_manifest(r#"{"version":"1.5.0"}"#).is_none());
        assert!(parse_manifest("not json").is_none());
    }

    fn spawn_server(
        listener: TcpListener,
        responses: Vec<(&'static str, Vec<u8>)>,
    ) -> (Arc<AtomicBool>, thread::JoinHandle<()>) {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            for stream in listener.incoming() {
                if stop_thread.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut stream) = stream else { continue };
                let mut request = [0u8; 2048];
                let _ = stream.read(&mut request);
                let request_text = String::from_utf8_lossy(&request);
                let path = request_text
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/");
                let (status, body) = responses
                    .iter()
                    .find(|(route, _)| *route == path)
                    .map(|(_, body)| ("200 OK", body.clone()))
                    .unwrap_or(("404 Not Found", b"not found".to_vec()));
                let header = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(&body);
                let _ = stream.flush();
            }
        });
        (stop, handle)
    }

    #[test]
    fn update_check_reads_release_and_manifest() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let manifest = format!(
            r#"{{"version":"1.5.0","msi_url":"{base}/BornCompress-Setup.msi","sha256":"","size":0}}"#
        );
        let release = format!(
            r#"{{"tag_name":"v1.5.0","draft":false,"prerelease":false,"assets":[{{"name":"latest.json","browser_download_url":"{base}/latest.json"}},{{"name":"BornCompress-Setup.msi","browser_download_url":"{base}/BornCompress-Setup.msi","size":1234}}]}}"#
        );
        let (stop, _handle) = spawn_server(
            listener,
            vec![
                ("/release.json", release.into_bytes()),
                ("/latest.json", manifest.into_bytes()),
            ],
        );
        let info = check_for_update_from_url(&format!("{base}/release.json"), "1.4.0").unwrap();
        assert_eq!(info.version, "1.5.0");
        assert_eq!(info.sha256, "");
        assert!(info.msi_url.ends_with("/BornCompress-Setup.msi"));
        assert!(check_for_update_from_url(&format!("{base}/release.json"), "1.5.0").is_none());
        stop.store(true, Ordering::SeqCst);
    }

    #[test]
    fn download_verifies_checksum_and_reports_progress() {
        let payload = vec![7u8; 64 * 1024];
        let sha = {
            let mut hasher = Sha256::new();
            hasher.update(&payload);
            format!("{:x}", hasher.finalize())
        };
        let (base, stop, _handle) = {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
            let (stop, handle) =
                spawn_server(listener, vec![("/BornCompress-Setup.msi", payload.clone())]);
            (base, stop, handle)
        };
        let info = UpdateInfo {
            version: "1.5.0".to_string(),
            msi_url: format!("{base}/BornCompress-Setup.msi"),
            sha256: sha.clone(),
            size: payload.len() as u64,
        };
        let dir = std::env::temp_dir().join(format!(
            "borncompress-update-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let dest = dir.join("update.msi");
        let mut last = 0;
        download_update(&info, &dest, |percent| last = percent).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), payload);
        assert_eq!(last, 100);

        let mut bad = info.clone();
        bad.sha256 = "00".repeat(32);
        let bad_dest = dir.join("bad.msi");
        assert!(download_update(&bad, &bad_dest, |_| {}).is_err());
        assert!(!bad_dest.exists());
        let part = dir.join("bad.msi.part");
        assert!(!part.exists());
        let _ = fs::remove_dir_all(&dir);
        stop.store(true, Ordering::SeqCst);
    }
}
