//! The MCP protocol: lines that are not a correct request.

mod common;
use common::*;

#[test]
fn a_bad_line_gets_an_error_and_the_server_goes_on() {
    let mut tv = Tv::new("lines", TUBE);
    for (line, code) in [
        (&b"{bad"[..], -32700),
        (
            b"{\"id\": 1, \"method\": \"ping\", \"x\": \"\xff\"}",
            -32700,
        ),
        (b"[{\"id\": 1, \"method\": \"ping\"}]", -32600),
        (b"7", -32600),
        (b"{\"id\": 1, \"method\": \"no\"}", -32601),
    ] {
        assert_eq!(tv.line(line)["error"]["code"], code);
    }
    assert!(tv.line(b"{\"id\": 2, \"method\": \"ping\"}")["result"].is_object());
}

#[test]
fn the_server_names_only_a_version_that_it_knows() {
    let mut tv = Tv::new("version", TUBE);
    for (asked, answer) in [("2025-06-18", "2025-06-18"), ("banana", "2025-11-25")] {
        let m = format!("{{\"id\": 1, \"method\": \"initialize\", \"params\": {{\"protocolVersion\": \"{asked}\"}}}}");
        assert_eq!(tv.line(m.as_bytes())["result"]["protocolVersion"], answer);
    }
}
