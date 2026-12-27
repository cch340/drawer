//! Fetching a file, or asking a service something, over HTTPS with Windows' own HTTP client (WinHTTP): it uses the PC's proxy
//! settings and certificates. Only `https://` is allowed, except to this PC itself, for tests.

use std::ffi::c_void;
use std::io::Write;
use windows::Win32::Networking::WinHttp::*;
use windows::core::{HSTRING, PCWSTR, w};

/// Closes the handle when it goes.
struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void) -> Result<Handle, String> {
        if raw.is_null() { Err(said(windows::core::Error::from_thread())) } else { Ok(Handle(raw)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: a handle WinHTTP gave out, closed once.
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

/// What went wrong, for the person. WinHTTP's codes have no text of their own in Windows' list.
fn said(e: windows::core::Error) -> String {
    match e.code().0 as u32 & 0xFFFF {
        12002 => "the server took too long to answer".into(),
        12007 | 12029 | 12030 => "there's no connection to the server".into(),
        12175 => "the connection isn't secure".into(),
        code => format!("the connection failed (code {code})"),
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Address {
    secure: bool,
    host: String,
    port: u16,
    path: String,
}

fn parse(url: &str) -> Option<Address> {
    let (secure, rest) = match url.split_once("://")? {
        ("https", rest) => (true, rest),
        ("http", rest) => (false, rest),
        _ => return None,
    };
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let (host, port) = match host.split_once(':') {
        Some((host, port)) => (host, port.parse().ok()?),
        None => (host, if secure { 443 } else { 80 }),
    };
    let fine = !host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    let path = if path.is_empty() { "/" } else { path };
    (fine && (secure || host == "127.0.0.1")).then(|| Address { secure, host: host.into(), port, path: path.into() })
}

/// Gets `url` into `to`: at most `limit` bytes. Redirects are followed, but never from HTTPS to
/// HTTP. `progress` hears how much has come and how much there is, if the server said. Blocks.
pub fn get(url: &str, limit: u64, to: &mut dyn Write, mut progress: impl FnMut(u64, Option<u64>)) -> Result<(), String> {
    let at = parse(url).ok_or("the address isn't one Drawer uses")?;
    let too_big = || "it's bigger than it should be".to_string();
    // SAFETY: every handle is checked and outlives the calls that use it; buffers match their sizes.
    unsafe {
        let session = Handle::new(WinHttpOpen(w!("Drawer"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(session.0, 15_000, 15_000, 30_000, 30_000).map_err(said)?;
        let server = Handle::new(WinHttpConnect(session.0, &HSTRING::from(&at.host), at.port, 0))?;
        let secure = if at.secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        let path = HSTRING::from(&at.path);
        let request = Handle::new(WinHttpOpenRequest(server.0, w!("GET"), &path, PCWSTR::null(), PCWSTR::null(), std::ptr::null(), secure))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(said)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(said)?;
        match number(&request, WINHTTP_QUERY_STATUS_CODE) {
            Some(200) => {}
            Some(status) => return Err(format!("the server answered {status}")),
            None => return Err("the server's answer made no sense".into()),
        }
        let total = number(&request, WINHTTP_QUERY_CONTENT_LENGTH).map(u64::from);
        if total.is_some_and(|t| t > limit) {
            return Err(too_big());
        }
        let mut buffer = vec![0u8; 64 * 1024];
        let mut done = 0u64;
        loop {
            let mut read = 0u32;
            WinHttpReadData(request.0, buffer.as_mut_ptr() as *mut _, buffer.len() as u32, &mut read).map_err(said)?;
            if read == 0 {
                break;
            }
            done += u64::from(read);
            if done > limit {
                return Err(too_big());
            }
            to.write_all(&buffer[..read as usize]).map_err(|e| e.to_string())?;
            progress(done, total);
        }
        if total.is_some_and(|t| t != done) {
            return Err("the connection was cut off".into());
        }
    }
    Ok(())
}

/// What a service answered, whatever its status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub status: u32,
    pub body: Vec<u8>,
}

/// Sends `body` to `url` and gives the answer, at most `limit` bytes. Redirects aren't followed:
/// `headers` may hold a key that's for this server only. Blocks.
pub fn send(method: &str, url: &str, headers: &[(&str, &str)], body: &[u8], limit: usize) -> Result<Answer, String> {
    let at = parse(url).ok_or("the address isn't one Drawer uses")?;
    let odd = |s: &str| s.contains(['\r', '\n']);
    if headers.iter().any(|(name, value)| odd(name) || odd(value)) {
        return Err("the request made no sense".into());
    }
    let headers: Vec<u16> = headers.iter().flat_map(|(name, value)| format!("{name}: {value}\r\n").encode_utf16().collect::<Vec<_>>()).collect();
    let length = u32::try_from(body.len()).map_err(|_| "it's bigger than it should be")?;
    // SAFETY: as in `get`; `body` and `headers` outlive the request.
    unsafe {
        let session = Handle::new(WinHttpOpen(w!("Drawer"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(session.0, 15_000, 15_000, 30_000, 30_000).map_err(said)?;
        let server = Handle::new(WinHttpConnect(session.0, &HSTRING::from(&at.host), at.port, 0))?;
        let secure = if at.secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        let (method, path) = (HSTRING::from(method), HSTRING::from(&at.path));
        let request = Handle::new(WinHttpOpenRequest(server.0, &method, &path, PCWSTR::null(), PCWSTR::null(), std::ptr::null(), secure))?;
        let off = (WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES).to_ne_bytes();
        WinHttpSetOption(Some(request.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&off)).map_err(said)?;
        let sent = (!body.is_empty()).then_some(body.as_ptr() as *const c_void);
        WinHttpSendRequest(request.0, (!headers.is_empty()).then_some(&headers[..]), sent, length, length, 0).map_err(said)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(said)?;
        let status = number(&request, WINHTTP_QUERY_STATUS_CODE).ok_or("the server's answer made no sense")?;
        let (mut body, mut buffer) = (Vec::new(), vec![0u8; 64 * 1024]);
        loop {
            let mut read = 0u32;
            WinHttpReadData(request.0, buffer.as_mut_ptr() as *mut _, buffer.len() as u32, &mut read).map_err(said)?;
            if read == 0 {
                return Ok(Answer { status, body });
            }
            body.extend_from_slice(&buffer[..read as usize]);
            if body.len() > limit {
                return Err("it's bigger than it should be".into());
            }
        }
    }
}

/// A number from the answer's headers.
unsafe fn number(request: &Handle, what: u32) -> Option<u32> {
    let mut value = 0u32;
    let mut size = 4u32;
    unsafe {
        WinHttpQueryHeaders(
            request.0,
            what | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut value as *mut u32 as *mut _),
            &mut size,
            std::ptr::null_mut(),
        )
        .ok()?
    };
    Some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn only_secure_addresses_or_this_pc() {
        let a = parse("https://github.com/cch340/drawer?x=1").unwrap();
        assert_eq!((a.secure, a.host.as_str(), a.port, a.path.as_str()), (true, "github.com", 443, "/cch340/drawer?x=1"));
        assert_eq!(parse("http://127.0.0.1:8080").unwrap(), Address { secure: false, host: "127.0.0.1".into(), port: 8080, path: "/".into() });
        for bad in ["http://github.com/x", "ftp://github.com", "https://", "https://me@github.com/x", "github.com", r"\\server\share"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    /// Answers one request on this PC with `reply`.
    fn serve(reply: Vec<u8>) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 4096]);
            let _ = stream.write_all(&reply);
        });
        url
    }

    fn reply(status: &str, length: usize, body: &[u8]) -> Vec<u8> {
        [format!("HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n").as_bytes(), body].concat()
    }

    #[test]
    fn a_request_carries_its_headers_and_body_and_stays_with_its_server() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/ask?x=1", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let (mut got, mut buffer) = (Vec::new(), [0; 4096]);
            while !got.ends_with(b"hello") {
                let n = stream.read(&mut buffer).unwrap();
                got.extend_from_slice(&buffer[..n]);
            }
            stream.write_all(b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:9/\r\nContent-Length: 3\r\nConnection: close\r\n\r\nno!").unwrap();
            String::from_utf8(got).unwrap()
        });
        let answer = send("PATCH", &url, &[("Authorization", "Bearer x")], b"hello", 100).unwrap();
        assert_eq!(answer, Answer { status: 302, body: b"no!".to_vec() });
        let got = server.join().unwrap();
        assert!(got.starts_with("PATCH /ask?x=1 HTTP/1.1\r\n") && got.contains("Authorization: Bearer x\r\n"), "{got}");
        assert!(send("GET", &url, &[("A", "b\r\nC: d")], b"", 100).is_err(), "no header inside another");
    }

    #[test]
    fn a_file_comes_whole_or_not_at_all() {
        let body: Vec<u8> = (0..200_000u32).map(|n| n as u8).collect();
        let (mut got, mut heard) = (Vec::new(), (0, None));
        get(&serve(reply("200 OK", body.len(), &body)), 1 << 20, &mut got, |done, total| heard = (done, total)).unwrap();
        assert_eq!((got == body, heard), (true, (200_000, Some(200_000))));
        let fails = |reply: Vec<u8>, limit| get(&serve(reply), limit, &mut Vec::new(), |_, _| {}).unwrap_err();
        assert_eq!(fails(reply("404 Not Found", 0, b""), 100), "the server answered 404");
        assert_eq!(fails(reply("200 OK", body.len(), &body), 1000), "it's bigger than it should be");
        fails(reply("200 OK", 100, b"short"), 1000);
    }
}
