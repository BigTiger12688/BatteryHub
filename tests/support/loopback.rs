//! Minimal OpenAI-style HTTP fixture for loopback-only tests.
use serde_json::{Value, json};
use std::{io::Read, net::TcpStream, time::Duration};
pub fn read_request(stream: &mut TcpStream) -> (String, Value) {
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut data = Vec::new();
    let mut buffer = [0; 4096];
    loop {
        let n = stream.read(&mut buffer).unwrap();
        assert!(n > 0);
        assert!(data.len() + n <= 2_000_000);
        data.extend_from_slice(&buffer[..n]);
        if let Some(i) = data.windows(4).position(|s| s == b"\r\n\r\n") {
            let lines = String::from_utf8(data[..i].to_vec())
                .unwrap()
                .to_ascii_lowercase();
            let len: usize = lines
                .lines()
                .find_map(|s| s.strip_prefix("content-length: "))
                .unwrap()
                .parse()
                .unwrap();
            if data.len() >= i + 4 + len {
                return (
                    lines,
                    serde_json::from_slice(&data[i + 4..i + 4 + len]).unwrap(),
                );
            }
        }
    }
}

pub fn response(code: u16, message: &str, extra: &str) -> String {
    format!(
        "HTTP/1.1 {code} Mock\r\n{extra}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{message}",
        message.len()
    )
}
pub fn ok(m: Value) -> String {
    let v = json!({"usage":{"total_tokens":100},"choices":[{"message":m}]});
    response(200, &v.to_string(), "")
}
pub fn call(name: &str, args: Value) -> Value {
    json!({"type":"function","id":format!("call-{name}"),"function":{"name":name,"arguments":args.to_string()}})
}
