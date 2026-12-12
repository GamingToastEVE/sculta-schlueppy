mod common;

use sculta_rig::live::{bind, serve, LiveSources};
use sculta_rig::nif::skeleton::skeleton_to_nif;
use sculta_rig::nif::BS_VERSION_SSE;
use std::io::{Read, Write};
use std::net::TcpStream;

fn get(port: u16, path: &str) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    write!(s, "GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n").expect("send");
    let mut out = String::new();
    s.read_to_string(&mut out).expect("read");
    out
}

#[test]
fn live_viewer_serves_page_and_tracks_changes() {
    let dir = common::scratch("live");
    let file = dir.join("skeleton.nif");
    skeleton_to_nif(&common::skyrim_skeleton(1.0, 13.0, false), BS_VERSION_SSE)
        .expect("nif")
        .write_file(&file)
        .expect("write");
    let sources = LiveSources {
        input: file.clone(),
        skeleton: None,
        compare: None,
    };
    let v1 = sources.version();

    let listener = bind(0).expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let s2 = sources.clone();
    let server = std::thread::spawn(move || serve(&listener, &s2, Some(4)).expect("serve"));

    let page = get(port, "/");
    assert!(page.starts_with("HTTP/1.1 200"));
    assert!(
        page.contains(&format!("\"live\":\"{v1}\"")),
        "page carries its version"
    );
    assert!(page.contains("NPC Spine2 [Spn2]"));
    assert!(get(port, "/version").ends_with(&v1));

    // Change the file: the version changes and the page shows the new bone.
    std::thread::sleep(std::time::Duration::from_millis(20));
    skeleton_to_nif(&common::skyrim_skeleton(1.0, 13.0, true), BS_VERSION_SSE)
        .expect("nif")
        .write_file(&file)
        .expect("write");
    let v2 = sources.version();
    assert_ne!(v1, v2);
    assert!(get(port, "/").contains("L Breast01"));
    assert!(get(port, "/nope").starts_with("HTTP/1.1 404"));
    server.join().expect("server thread");

    // A broken file gives an error page that keeps polling instead of failing.
    std::fs::write(&file, b"not a nif").expect("write");
    let page = sources.page();
    assert!(page.contains("Cannot show the file yet") && page.contains("/version"));
    let _ = std::fs::remove_dir_all(&dir);
}
