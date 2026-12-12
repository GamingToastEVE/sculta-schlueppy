//! `sculta-rig serve`: a local live viewer. A tiny HTTP server on 127.0.0.1 serves the
//! viewer page; the page polls `/version` and reloads when a watched file changes.

use crate::commands::viewer_page;
use crate::RigError;
use std::hash::{Hash, Hasher};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::time::UNIX_EPOCH;

/// Files the live viewer shows and watches.
#[derive(Debug, Clone)]
pub struct LiveSources {
    pub input: PathBuf,
    pub skeleton: Option<PathBuf>,
    pub compare: Option<PathBuf>,
}

impl LiveSources {
    fn paths(&self) -> Vec<&PathBuf> {
        let mut v = vec![&self.input];
        v.extend(self.skeleton.as_ref());
        v.extend(self.compare.as_ref());
        v
    }

    /// Changes whenever a watched file's size or modification time changes.
    #[must_use]
    pub fn version(&self) -> String {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for p in self.paths() {
            p.hash(&mut h);
            match std::fs::metadata(p) {
                Ok(m) => {
                    m.len().hash(&mut h);
                    m.modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_nanos())
                        .hash(&mut h);
                }
                Err(_) => 0u8.hash(&mut h),
            }
        }
        format!("{:016x}", h.finish())
    }

    /// The viewer page for the current files, or an error page that keeps polling.
    #[must_use]
    pub fn page(&self) -> String {
        let version = self.version();
        match viewer_page(
            &self.input,
            self.skeleton.as_deref(),
            self.compare.as_deref(),
            Some(&version),
        ) {
            Ok((html, _, _)) => html,
            Err(e) => error_page(&e.to_string(), &version),
        }
    }
}

fn error_page(msg: &str, version: &str) -> String {
    let esc = msg
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>sculta-rig: error</title></head>\
         <body style=\"background:#15161a;color:#e6e6ea;font:14px system-ui;padding:24px\">\
         <h2 style=\"color:#ff7ab6\">Cannot show the file yet</h2><pre style=\"white-space:pre-wrap\">{esc}</pre>\
         <p style=\"color:#9a9caa\">Waiting for the file to change… (it may still be being written)</p>\
         <script>setInterval(async()=>{{try{{const v=(await (await fetch('/version',{{cache:'no-store'}})).text()).trim();\
         if(v&&v!=='{version}')location.reload();}}catch(_){{}}}},1000);</script></body></html>"
    )
}

fn respond(stream: &mut TcpStream, status: &str, ctype: &str, body: &[u8]) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)?;
    stream.flush()
}

fn handle(mut stream: TcpStream, sources: &LiveSources) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h)? == 0 || h.trim().is_empty() {
            break;
        }
    }
    let path = line.split_whitespace().nth(1).unwrap_or("/");
    let path = path.split('?').next().unwrap_or("/");
    match path {
        "/" | "/index.html" => respond(
            &mut stream,
            "200 OK",
            "text/html; charset=utf-8",
            sources.page().as_bytes(),
        ),
        "/version" => respond(
            &mut stream,
            "200 OK",
            "text/plain",
            sources.version().as_bytes(),
        ),
        _ => respond(&mut stream, "404 Not Found", "text/plain", b"not found"),
    }
}

/// Binds the live viewer to `127.0.0.1:port` (`0` = any free port).
pub fn bind(port: u16) -> Result<TcpListener, RigError> {
    TcpListener::bind(("127.0.0.1", port)).map_err(|e| {
        RigError::Io(format!(
            "cannot listen on 127.0.0.1:{port}: {e} (try another --port)"
        ))
    })
}

/// Serves requests until `max_requests` have been handled (`None` = forever).
pub fn serve(
    listener: &TcpListener,
    sources: &LiveSources,
    max_requests: Option<usize>,
) -> Result<(), RigError> {
    for (i, stream) in listener.incoming().enumerate() {
        match stream {
            // A browser that closes the connection early is not an error for the server.
            Ok(s) => {
                let _ = handle(s, sources);
            }
            Err(e) => return Err(RigError::Io(format!("connection failed: {e}"))),
        }
        if max_requests.is_some_and(|m| i + 1 >= m) {
            break;
        }
    }
    Ok(())
}

/// Opens `url` in the default browser (best effort).
pub fn open_browser(url: &str) {
    let result = if cfg!(target_os = "windows") {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(url).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(url).spawn()
    };
    if result.is_err() {
        eprintln!("open {url} in your browser");
    }
}
