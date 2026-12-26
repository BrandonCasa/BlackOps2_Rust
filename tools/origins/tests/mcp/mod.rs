//! The alpha8 MCP plugin replies to each POST with a length-delimited JSON
//! response. Keep one connection so a restarted editor cannot inherit a test.
mod frame;
pub mod lab;
mod play;

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    time::Duration,
};

const ADDRESS: &str = "127.0.0.1:47800";

pub struct Mcp {
    socket: BufReader<TcpStream>,
    id: u32,
}

impl Mcp {
    pub fn connect() -> Result<Self> {
        let stream = TcpStream::connect(ADDRESS).context("open the lab with MCP Server enabled")?;
        stream.set_read_timeout(Some(Duration::from_secs(65)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        let mut client = Self {
            socket: BufReader::new(stream),
            id: 0,
        };
        let ready = client.request(
            "initialize",
            json!({
                "protocolVersion":"2025-06-18", "capabilities":{},
                "clientInfo":{"name":"origins-editor-test","version":env!("CARGO_PKG_VERSION")}
            }),
        )?;
        ensure!(
            ready["serverInfo"]["name"] == "renzora"
                && ready["protocolVersion"] == "2025-06-18"
                && ready["capabilities"]["tools"].is_object(),
            "expected Renzora MCP Server with the 2025-06-18 tools protocol"
        );
        client.request("notifications/initialized", json!({}))?;
        Ok(client)
    }

    fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        let notification = method == "notifications/initialized";
        let mut msg = json!({"jsonrpc":"2.0", "method":method, "params":params});
        if !notification {
            self.id += 1;
            msg["id"] = json!(self.id);
        }
        let body = msg.to_string();
        write!(
            self.socket.get_mut(),
            "POST /mcp HTTP/1.1\r\nHost: {ADDRESS}\r\nContent-Type: application/json\r\n\
             Accept: application/json, text/event-stream\r\nMCP-Protocol-Version: 2025-06-18\r\n\
             Content-Length: {}\r\n\r\n{body}",
            body.len()
        )?;
        let mut status = String::new();
        self.socket.read_line(&mut status)?;
        let expected = if notification { "202" } else { "200" };
        ensure!(
            status.split_whitespace().nth(1) == Some(expected),
            "MCP {method}: {status}"
        );
        let mut length = None;
        for header in self.socket.by_ref().lines() {
            let header = header?;
            if header.is_empty() {
                break;
            }
            if let Some(value) = header.strip_prefix("Content-Length: ") {
                length = Some(value.parse::<usize>()?);
            }
        }
        let length = length.context("MCP missing Content-Length")?;
        ensure!(length <= 64 * 1024 * 1024, "oversize MCP reply");
        let mut bytes = vec![0; length];
        self.socket.read_exact(&mut bytes)?;
        if notification {
            return Ok(Value::Null);
        }
        let mut reply: Value = serde_json::from_slice(&bytes)?;
        ensure!(
            reply["jsonrpc"] == "2.0" && reply["id"] == self.id && reply["error"].is_null(),
            "{method}: {}",
            reply["error"]
        );
        Ok(reply["result"].take())
    }

    pub fn call(&mut self, name: &str, args: Value) -> Result<Value> {
        let mut result = self
            .request("tools/call", json!({"name":name, "arguments":args}))
            .with_context(|| format!("MCP {name}"))?;
        let first = result["content"]
            .get_mut(0)
            .context("empty MCP tool result")?
            .take();
        ensure!(result["isError"] == false, "{name}: {}", first["text"]);
        Ok(first)
    }

    pub fn text(&mut self, name: &str, args: Value) -> Result<String> {
        let first = self.call(name, args)?;
        first["text"]
            .as_str()
            .map(str::to_owned)
            .context("expected MCP text")
    }
}
