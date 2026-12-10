// Small HTTPS downloads (calendar links, update installers) through Windows' own HTTP stack
// (Windows.Web.Http): it uses the system proxy settings, so it works on corporate networks, and
// adds nothing to the download size. Plus SHA-256 through Windows' CNG, for checking installers.

use std::time::{Duration, Instant};
use windows::core::HSTRING;
use windows::Foundation::Uri;
use windows::Storage::Streams::DataReader;
use windows::Web::Http::Filters::{HttpBaseProtocolFilter, HttpCacheReadBehavior};
use windows::Web::Http::HttpClient;

fn com() {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

/// Wait for a WinRT operation, cancelling it after `deadline`.
macro_rules! wait {
    ($op:expr, $deadline:expr) => {{
        let op = $op;
        loop {
            // AsyncStatus::Started is 0 (the type lives in the windows-future crate)
            match op.Status().map_err(|e| e.message().to_string())?.0 {
                0 => {
                    if Instant::now() > $deadline {
                        let _ = op.Cancel();
                        return Err("The server took too long to answer".to_string());
                    }
                    std::thread::sleep(Duration::from_millis(60));
                }
                _ => break op.GetResults().map_err(|e| e.message().to_string())?,
            }
        }
    }};
}

/// GET an https:// URL and return the body (at most `max` bytes). Follows redirects; never
/// answers from a stale cache (the server is always asked whether the copy is current).
pub fn get(url: &str, max: usize, timeout: Duration) -> Result<Vec<u8>, String> {
    if !url.starts_with("https://") {
        return Err("Only https:// links are supported".into());
    }
    com();
    let deadline = Instant::now() + timeout;
    let filter = HttpBaseProtocolFilter::new().map_err(|e| e.message().to_string())?;
    if let Ok(cc) = filter.CacheControl() {
        let _ = cc.SetReadBehavior(HttpCacheReadBehavior::MostRecent);
    }
    let client = HttpClient::Create(&filter).map_err(|e| e.message().to_string())?;
    if let Ok(h) = client.DefaultRequestHeaders() {
        if let Ok(ua) = h.UserAgent() {
            let _ = ua.TryParseAdd(&HSTRING::from(concat!("Deskbud/", env!("CARGO_PKG_VERSION"))));
        }
    }
    let uri = Uri::CreateUri(&HSTRING::from(url)).map_err(|_| "That doesn't look like a valid link".to_string())?;
    let resp = wait!(client.GetAsync(&uri).map_err(|e| e.message().to_string())?, deadline);
    if !resp.IsSuccessStatusCode().unwrap_or(false) {
        let code = resp.StatusCode().map(|c| c.0).unwrap_or(0);
        return Err(match code {
            401 | 403 => format!("The server refused (HTTP {code}). The link may have expired or been turned off"),
            404 => "Not found (HTTP 404). Check the link".to_string(),
            _ => format!("The server answered HTTP {code}"),
        });
    }
    let content = resp.Content().map_err(|e| e.message().to_string())?;
    let buf = wait!(content.ReadAsBufferAsync().map_err(|e| e.message().to_string())?, deadline);
    let n = buf.Length().map_err(|e| e.message().to_string())? as usize;
    if n > max {
        return Err(format!("That's too big ({} MB)", n / 1_000_000));
    }
    let mut out = vec![0u8; n];
    if n > 0 {
        let r = DataReader::FromBuffer(&buf).map_err(|e| e.message().to_string())?;
        r.ReadBytes(&mut out).map_err(|e| e.message().to_string())?;
    }
    Ok(out)
}

/// POST a JSON body to an https:// URL. Returns the HTTP status and the body, whatever the status
/// (APIs like Telegram's explain their errors in the body). Err only when there was no answer.
pub fn post_json(url: &str, json: &str, timeout: Duration) -> Result<(u16, String), String> {
    use windows::Storage::Streams::UnicodeEncoding;
    use windows::Web::Http::HttpStringContent;
    if !url.starts_with("https://") {
        return Err("Only https:// links are supported".into());
    }
    com();
    let deadline = Instant::now() + timeout;
    let filter = HttpBaseProtocolFilter::new().map_err(|e| e.message().to_string())?;
    if let Ok(cc) = filter.CacheControl() {
        let _ = cc.SetReadBehavior(HttpCacheReadBehavior::NoCache);
    }
    let client = HttpClient::Create(&filter).map_err(|e| e.message().to_string())?;
    let uri = Uri::CreateUri(&HSTRING::from(url)).map_err(|_| "That doesn't look like a valid link".to_string())?;
    let body = HttpStringContent::CreateFromStringWithEncodingAndMediaType(&HSTRING::from(json), UnicodeEncoding::Utf8, &HSTRING::from("application/json"))
        .map_err(|e| e.message().to_string())?;
    let resp = wait!(client.PostAsync(&uri, &body).map_err(|e| e.message().to_string())?, deadline);
    let code = resp.StatusCode().map(|c| c.0 as u16).unwrap_or(0);
    let content = resp.Content().map_err(|e| e.message().to_string())?;
    let text = wait!(content.ReadAsStringAsync().map_err(|e| e.message().to_string())?, deadline);
    Ok((code, text.to_string()))
}

/// A multipart/form-data body: text fields, then one file. Returns (boundary, body).
pub fn multipart(fields: &[(&str, String)], file_field: &str, file_name: &str, data: &[u8]) -> (String, Vec<u8>) {
    // a boundary that can't be in the file: random enough, and checked
    let mut n = 0u64;
    let boundary = loop {
        let b = format!("----deskbud{:016x}{n}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0));
        if !data.windows(b.len()).any(|w| w == b.as_bytes()) {
            break b;
        }
        n += 1;
    };
    // quotes and line breaks would end the header early
    let name: String = file_name.chars().map(|c| if c == '"' || c.is_control() { '_' } else { c }).collect();
    let mut body = Vec::with_capacity(data.len() + 512);
    for (k, v) in fields {
        body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").as_bytes());
    }
    body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{file_field}\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes());
    body.extend_from_slice(data);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (boundary, body)
}

/// POST a file as multipart/form-data (a Telegram upload). Like post_json: the status and body
/// whatever the status, Err only when there was no answer.
pub fn post_file(url: &str, fields: &[(&str, String)], file_field: &str, file_name: &str, data: &[u8], timeout: Duration) -> Result<(u16, String), String> {
    use windows::Storage::Streams::DataWriter;
    use windows::Web::Http::Headers::HttpMediaTypeHeaderValue;
    use windows::Web::Http::{HttpBufferContent, IHttpContent};
    use windows::core::Interface;
    if !url.starts_with("https://") {
        return Err("Only https:// links are supported".into());
    }
    com();
    let deadline = Instant::now() + timeout;
    let (boundary, body) = multipart(fields, file_field, file_name, data);
    let e = |e: windows::core::Error| e.message().to_string();
    let w = DataWriter::new().map_err(e)?;
    w.WriteBytes(&body).map_err(e)?;
    let buf = w.DetachBuffer().map_err(e)?;
    let content = HttpBufferContent::CreateFromBuffer(&buf).map_err(e)?;
    content
        .Headers()
        .map_err(e)?
        .SetContentType(&HttpMediaTypeHeaderValue::Parse(&HSTRING::from(format!("multipart/form-data; boundary={boundary}"))).map_err(e)?)
        .map_err(e)?;
    let filter = HttpBaseProtocolFilter::new().map_err(e)?;
    if let Ok(cc) = filter.CacheControl() {
        let _ = cc.SetReadBehavior(HttpCacheReadBehavior::NoCache);
    }
    let client = HttpClient::Create(&filter).map_err(e)?;
    let uri = Uri::CreateUri(&HSTRING::from(url)).map_err(|_| "That doesn't look like a valid link".to_string())?;
    let content: IHttpContent = content.cast().map_err(e)?;
    let resp = wait!(client.PostAsync(&uri, &content).map_err(e)?, deadline);
    let code = resp.StatusCode().map(|c| c.0 as u16).unwrap_or(0);
    let text = wait!(resp.Content().map_err(e)?.ReadAsStringAsync().map_err(e)?, deadline);
    Ok((code, text.to_string()))
}

/// How big the file at this link is, from the server's Content-Length. Reads only the headers,
/// then closes the connection, so nothing is downloaded. (A GET, not a HEAD: some download hosts
/// refuse HEAD.)
pub fn size(url: &str, timeout: Duration) -> Result<u64, String> {
    use windows::Web::Http::HttpCompletionOption;
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Not a web link".into());
    }
    com();
    let deadline = Instant::now() + timeout;
    let client = HttpClient::new().map_err(|e| e.message().to_string())?;
    let uri = Uri::CreateUri(&HSTRING::from(url)).map_err(|_| "That doesn't look like a valid link".to_string())?;
    let resp = wait!(client.GetWithOptionAsync(&uri, HttpCompletionOption::ResponseHeadersRead).map_err(|e| e.message().to_string())?, deadline);
    let n = (|| -> windows::core::Result<u64> {
        let ok = resp.IsSuccessStatusCode()?;
        let n = resp.Content()?.Headers()?.ContentLength()?.Value()?;
        Ok(if ok { n } else { 0 })
    })();
    // stop the body here
    let _ = resp.Close();
    let _ = client.Close();
    match n {
        Ok(n) if n > 0 => Ok(n),
        _ => Err("The server didn't say how big it is".into()),
    }
}

/// Lower-case hex SHA-256.
pub fn sha256(data: &[u8]) -> String {
    use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
    let mut out = [0u8; 32];
    let ok = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) }.is_ok();
    if !ok {
        return String::new();
    }
    out.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multipart_body_has_fields_file_and_end() {
        let (b, body) = multipart(&[("chat_id", "42".into())], "document", "a \"b\".txt", b"hi\r\n");
        let s = String::from_utf8(body).unwrap();
        assert!(s.starts_with(&format!("--{b}\r\nContent-Disposition: form-data; name=\"chat_id\"\r\n\r\n42\r\n")), "{s}");
        assert!(s.contains("name=\"document\"; filename=\"a _b_.txt\"\r\n"), "{s}");
        assert!(s.ends_with(&format!("\r\n\r\nhi\r\n\r\n--{b}--\r\n")), "{s}");
    }

    #[test]
    fn sha256_matches_known_values() {
        assert_eq!(sha256(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn refuses_plain_http() {
        assert!(get("http://example.com", 10, Duration::from_secs(1)).is_err());
    }
}

#[cfg(test)]
mod live {
    /// Real network: the published release's checksum file, through GitHub's redirect.
    #[test]
    #[ignore = "network; run with --ignored"]
    fn fetches_a_release_file() {
        let b = super::get("https://github.com/nijil71/Deskbud/releases/download/v1.0.13/SHA256SUMS.txt", 65536, std::time::Duration::from_secs(30)).unwrap();
        let s = String::from_utf8_lossy(&b);
        assert!(s.contains("Deskbud_1.0.13_x64-setup.exe"), "{s}");
        println!("{s}");
        let want = s.lines().find(|l| l.ends_with("x64-setup.exe")).unwrap().split_whitespace().next().unwrap().to_string();
        let exe = super::get("https://github.com/nijil71/Deskbud/releases/download/v1.0.13/Deskbud_1.0.13_x64-setup.exe", 80 << 20, std::time::Duration::from_secs(300)).unwrap();
        assert_eq!(super::sha256(&exe), want);
        println!("installer: {} bytes, checksum matches", exe.len());
    }
}
