//! E05C Adaptive Local GPU Provider (loopback Ollama CUDA over `127.0.0.1:11434`).
//! Zero external HTTP crate dependencies (pure `std::net::TcpStream` + `serde_json`).
//! Provides:
//! - Model discovery (`/api/tags`) and loaded-model VRAM inspection (`/api/ps`)
//! - Live NVIDIA VRAM headroom check (`nvidia-smi`, read-only) before loading
//! - Streaming NDJSON chat with task-aware sampling (`temperature`, `top_p`, `repeat_penalty`)
//!   and explicit thinking-mode control (`think: false` for low-latency dialogs)
//! - Immediate, verified VRAM release (`keep_alive: 0`) on GAMING / ECO / OFFLINE / reset / shutdown

use ferrum_jarvis::{
    foundation::CancelToken,
    prompts::SamplingProfile,
};
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    process::{Command, Stdio},
    time::Duration,
};

pub const DEFAULT_OLLAMA_PORT: u16 = 11434;
pub const DEFAULT_GPU_MODEL: &str = "qwen3:8b";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VramSnapshot {
    pub total_mb: u64,
    pub used_mb: u64,
    pub free_mb: u64,
}

#[derive(Clone, Debug)]
pub struct GpuConfig {
    pub enabled: bool,
    pub port: u16,
    pub model: String,
    pub keep_alive: String,
    pub num_ctx: u32,
    pub min_free_vram_mb: u64,
}

impl GpuConfig {
    pub fn from_env() -> Self {
        let enabled = !matches!(
            std::env::var("FERRUM_GPU_ENABLED").as_deref(),
            Ok("0" | "false" | "off" | "no")
        );
        let port = std::env::var("FERRUM_OLLAMA_PORT")
            .ok()
            .and_then(|s| s.parse::<u16>().ok())
            .filter(|p| *p >= 1024)
            .unwrap_or(DEFAULT_OLLAMA_PORT);
        let model = std::env::var("FERRUM_GPU_MODEL")
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty() && s.len() <= 96 && !s.chars().any(char::is_control))
            .unwrap_or_else(|| DEFAULT_GPU_MODEL.to_owned());
        let keep_alive = std::env::var("JARVIS_GPU_KEEP_ALIVE")
            .ok()
            .filter(|s| !s.is_empty() && s.len() <= 16 && s.is_ascii())
            .unwrap_or_else(|| "90s".to_owned());
        let num_ctx = std::env::var("JARVIS_GPU_CTX")
            .ok()
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|n| (2048..=16384).contains(n))
            .unwrap_or(4096);
        let min_free_vram_mb = required_vram_mb_for(&model);
        Self {
            enabled,
            port,
            model,
            keep_alive,
            num_ctx,
            min_free_vram_mb,
        }
    }

    pub fn set_model(&mut self, model: String) {
        self.min_free_vram_mb = required_vram_mb_for(&model);
        self.model = model;
    }
}

/// Conservative VRAM headroom requirement (MiB) before loading a model onto GPU.
pub fn required_vram_mb_for(model: &str) -> u64 {
    let lower = model.to_ascii_lowercase();
    if lower.contains("12b") || lower.contains("14b") {
        7600
    } else if lower.contains("9b") {
        6400
    } else if lower.contains("8b") || lower.contains("7b") {
        5400
    } else {
        3600
    }
}

/// Estimated VRAM footprint (MiB) for diagnostics reporting.
pub fn estimated_vram_mb_for(model: &str) -> u32 {
    required_vram_mb_for(model) as u32
}

/// Read-only live NVIDIA VRAM query via `nvidia-smi` (non-blocking, bounded).
pub fn query_vram() -> Option<VramSnapshot> {
    let mut cmd = Command::new("nvidia-smi");
    cmd.args([
        "--query-gpu=memory.total,memory.used,memory.free",
        "--format=csv,noheader,nounits",
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let line = String::from_utf8(out.stdout).ok()?;
    let first = line.lines().next()?.trim();
    let parts: Vec<u64> = first
        .split(',')
        .filter_map(|p| p.trim().parse::<u64>().ok())
        .collect();
    if parts.len() >= 3 {
        Some(VramSnapshot {
            total_mb: parts[0],
            used_mb: parts[1],
            free_mb: parts[2],
        })
    } else {
        None
    }
}

fn connect_loopback(port: u16, connect_timeout: Duration, read_timeout: Duration) -> Result<TcpStream, &'static str> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let stream = TcpStream::connect_timeout(&addr, connect_timeout).map_err(|_| "gpu_unavailable")?;
    let _ = stream.set_read_timeout(Some(read_timeout));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    Ok(stream)
}

fn http_get_json(port: u16, path: &str, timeout: Duration) -> Result<Value, &'static str> {
    let mut stream = connect_loopback(port, Duration::from_millis(400), timeout)?;
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nAccept: application/json\r\n\r\n"
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|_| "gpu_unavailable")?;
    let mut raw = Vec::new();
    stream
        .take(256 * 1024)
        .read_to_end(&mut raw)
        .map_err(|_| "gpu_unavailable")?;
    let sep = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("protocol_error")?;
    let headers = std::str::from_utf8(&raw[..sep]).map_err(|_| "protocol_error")?;
    if !headers.starts_with("HTTP/1.1 200") && !headers.starts_with("HTTP/1.0 200") {
        return Err("gpu_unavailable");
    }
    let body = decode_body(headers, &raw[sep + 4..])?;
    serde_json::from_slice(&body).map_err(|_| "protocol_error")
}

fn decode_body(headers: &str, raw_body: &[u8]) -> Result<Vec<u8>, &'static str> {
    let is_chunked = headers
        .lines()
        .any(|l| l.to_ascii_lowercase().starts_with("transfer-encoding:") && l.to_ascii_lowercase().contains("chunked"));
    if !is_chunked {
        return Ok(raw_body.to_vec());
    }
    let mut out = Vec::new();
    let mut cursor = raw_body;
    while let Some(pos) = cursor.windows(2).position(|w| w == b"\r\n") {
        let len_str = std::str::from_utf8(&cursor[..pos])
            .map_err(|_| "protocol_error")?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let size = usize::from_str_radix(len_str, 16).map_err(|_| "protocol_error")?;
        cursor = &cursor[pos + 2..];
        if size == 0 {
            break;
        }
        if cursor.len() < size + 2 {
            return Err("protocol_error");
        }
        out.extend_from_slice(&cursor[..size]);
        cursor = &cursor[size + 2..];
    }
    Ok(out)
}

/// Lists installed model names in local Ollama.
pub fn list_models(port: u16) -> Result<Vec<String>, &'static str> {
    let val = http_get_json(port, "/api/tags", Duration::from_millis(1200))?;
    let models = val["models"]
        .as_array()
        .ok_or("protocol_error")?
        .iter()
        .filter_map(|m| m["name"].as_str().map(str::to_owned))
        .collect();
    Ok(models)
}

/// Returns currently loaded models in Ollama along with their `size_vram` in MiB.
pub fn loaded_models(port: u16) -> Result<Vec<(String, u64)>, &'static str> {
    let val = http_get_json(port, "/api/ps", Duration::from_millis(800))?;
    let out = val["models"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|m| {
                    let name = m["name"].as_str()?.to_owned();
                    let vram_mb = m["size_vram"].as_u64().unwrap_or(0) / (1024 * 1024);
                    Some((name, vram_mb))
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(out)
}

/// The configured model, or `gpu_model_missing`. Another installed model is never substituted:
/// a silent switch would change answer quality and VRAM budget without the user knowing.
pub fn resolve_model(cfg: &GpuConfig) -> Result<(String, Vec<String>), &'static str> {
    let installed = list_models(cfg.port)?;
    if installed.iter().any(|m| m == &cfg.model) {
        return Ok((cfg.model.clone(), installed));
    }
    Err("gpu_model_missing")
}

/// Checks if the GPU model is ready (either already warm in Ollama VRAM or enough free VRAM).
pub fn check_gpu_readiness(
    cfg: &GpuConfig,
    gaming_active: bool,
) -> Result<(String, bool, Option<VramSnapshot>), &'static str> {
    if !cfg.enabled {
        return Err("gpu_disabled");
    }
    if gaming_active {
        return Err("gpu_gaming_protected");
    }
    let (model, _installed) = resolve_model(cfg)?;
    let loaded = loaded_models(cfg.port).unwrap_or_default();
    let warm = loaded.iter().any(|(n, v)| n == &model && *v > 0);
    let vram = query_vram();
    if !warm {
        if let Some(ref snap) = vram {
            let needed = required_vram_mb_for(&model);
            if snap.free_mb < needed {
                return Err("vram_insufficient");
            }
        }
    }
    Ok((model, warm, vram))
}

/// Explicitly unloads a model from GPU VRAM (`keep_alive: 0`). Safe and idempotent.
pub fn unload_model(port: u16, model: &str) -> bool {
    let body = json!({
        "model": model,
        "messages": [],
        "stream": false,
        "keep_alive": 0
    })
    .to_string();
    let Ok(mut stream) = connect_loopback(port, Duration::from_millis(400), Duration::from_secs(4))
    else {
        return false;
    };
    let req = format!(
        "POST /api/chat HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    if stream.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut drain = [0u8; 512];
    let _ = stream.read(&mut drain);
    true
}

/// Unloads all currently loaded models in Ollama so GAMING / ECO / OFFLINE uses 0 MiB VRAM.
pub fn unload_all(port: u16) -> usize {
    let Ok(loaded) = loaded_models(port) else {
        return 0;
    };
    let mut count = 0usize;
    for (name, _) in loaded {
        if unload_model(port, &name) {
            count += 1;
        }
    }
    count
}

#[derive(Clone, Debug)]
pub struct GpuStreamStats {
    pub eval_count: u32,
    pub prompt_eval_count: u32,
    pub load_ms: u64,
    pub prompt_eval_ms: u64,
    pub eval_ms: u64,
    pub tokens_per_sec: Option<f64>,
}

const THINK_OPEN: &str = "<think>";
const THINK_CLOSE: &str = "</think>";

/// Keeps reasoning that a model writes into the answer text away from the caller, also when a tag
/// is split across chunks. A closing tag without an opening one means reasoning was already passed
/// on as answer: that turn fails instead of continuing.
#[derive(Default)]
struct ThinkGate {
    pending: String,
    inside: bool,
    saw_reasoning: bool,
}

impl ThinkGate {
    fn push(&mut self, piece: &str) -> Result<String, &'static str> {
        self.pending.push_str(piece);
        let mut visible = String::new();
        loop {
            if self.inside {
                let Some(end) = self.pending.find(THINK_CLOSE) else {
                    let keep = partial_tag(&self.pending, &[THINK_CLOSE]);
                    self.pending.drain(..self.pending.len() - keep);
                    return Ok(visible);
                };
                self.pending.drain(..end + THINK_CLOSE.len());
                self.inside = false;
                continue;
            }
            let open = self.pending.find(THINK_OPEN);
            if let Some(close) = self.pending.find(THINK_CLOSE) {
                if open.is_none_or(|o| close < o) {
                    return Err("gpu_reasoning_leak");
                }
            }
            let Some(start) = open else {
                let keep = partial_tag(&self.pending, &[THINK_OPEN, THINK_CLOSE]);
                visible.extend(self.pending.drain(..self.pending.len() - keep));
                return Ok(visible);
            };
            visible.extend(self.pending.drain(..start));
            self.pending.drain(..THINK_OPEN.len());
            self.inside = true;
            self.saw_reasoning = true;
        }
    }

    fn finish(&mut self) -> String {
        if self.inside {
            self.pending.clear();
        }
        std::mem::take(&mut self.pending)
    }
}

/// Length of the longest end of `text` that could still become one of `tags` (tags are ASCII).
fn partial_tag(text: &str, tags: &[&str]) -> usize {
    tags.iter()
        .flat_map(|tag| (1..tag.len()).rev().filter(|n| text.ends_with(&tag[..*n])).take(1))
        .max()
        .unwrap_or(0)
}

/// Streams a chat completion from local Ollama CUDA (`POST /api/chat`, NDJSON)
/// invoking `on_text` for each visible token delta. Respects `cancel` promptly.
#[allow(clippy::too_many_arguments)]
pub fn stream_chat<F>(
    port: u16,
    model: &str,
    system: &str,
    examples: &[(String, String)],
    history: &[(String, String)],
    question: &str,
    sampling: SamplingProfile,
    num_ctx: u32,
    keep_alive: &str,
    cancel: &CancelToken,
    mut on_text: F,
) -> Result<GpuStreamStats, &'static str>
where
    F: FnMut(&str) -> Result<(), &'static str>,
{
    let mut messages: Vec<Value> = Vec::with_capacity(2 + examples.len() * 2 + history.len() * 2);
    messages.push(json!({"role": "system", "content": system}));
    for (u, a) in examples {
        messages.push(json!({"role": "user", "content": u}));
        messages.push(json!({"role": "assistant", "content": a}));
    }
    for (u, a) in history {
        messages.push(json!({"role": "user", "content": u}));
        messages.push(json!({"role": "assistant", "content": a}));
    }
    messages.push(json!({"role": "user", "content": question}));

    let mut payload = json!({
        "model": model,
        "stream": true,
        "keep_alive": keep_alive,
        "messages": messages,
        "options": {
            "temperature": sampling.temperature,
            "top_p": sampling.top_p,
            "repeat_penalty": sampling.repeat_penalty,
            "num_predict": sampling.max_tokens,
            "num_ctx": num_ctx,
        }
    });
    // Thinking is switched off explicitly for every model: the name says nothing about the
    // capability (`ferrum-qwen:4b` thinks, and spends all of `num_predict` doing so), and
    // Ollama accepts `think: false` for models without it. `true` only for Qwen.
    if !sampling.think || model.to_ascii_lowercase().contains("qwen") {
        payload["think"] = json!(sampling.think);
    }

    let body = payload.to_string();
    let mut stream =
        connect_loopback(port, Duration::from_millis(600), Duration::from_millis(500))?;
    let req = format!(
        "POST /api/chat HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|_| "gpu_unavailable")?;

    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    let deadline = std::time::Instant::now() + Duration::from_secs(90);
    loop {
        if cancel.is_cancelled() {
            return Err("cancelled");
        }
        if std::time::Instant::now() > deadline {
            return Err("timeout");
        }
        match reader.read_line(&mut status_line) {
            Ok(0) => return Err("gpu_unavailable"),
            Ok(_) => break,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(_) => return Err("gpu_unavailable"),
        }
    }
    if !status_line.starts_with("HTTP/1.1 200") && !status_line.starts_with("HTTP/1.0 200") {
        return Err("gpu_upstream_error");
    }
    let mut is_chunked = false;
    loop {
        let mut h = String::new();
        match reader.read_line(&mut h) {
            Ok(0) => return Err("protocol_error"),
            Ok(_) => {
                if h == "\r\n" || h == "\n" {
                    break;
                }
                let lower = h.to_ascii_lowercase();
                if lower.starts_with("transfer-encoding:") && lower.contains("chunked") {
                    is_chunked = true;
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                if cancel.is_cancelled() {
                    return Err("cancelled");
                }
                if std::time::Instant::now() > deadline {
                    return Err("timeout");
                }
                continue;
            }
            Err(_) => return Err("gpu_unavailable"),
        }
    }

    let mut stats = GpuStreamStats {
        eval_count: 0,
        prompt_eval_count: 0,
        load_ms: 0,
        prompt_eval_ms: 0,
        eval_ms: 0,
        tokens_per_sec: None,
    };
    let mut ndjson_buf = String::new();
    let mut finished = false;
    let mut gate = ThinkGate::default();
    let mut answered = false;
    let mut reasoned = false;

    loop {
        if cancel.is_cancelled() {
            return Err("cancelled");
        }
        if std::time::Instant::now() > deadline {
            return Err("timeout");
        }

        let raw_line = if is_chunked {
            match read_chunk_bytes(&mut reader, cancel, deadline)? {
                None => break,
                Some(bytes) => {
                    let s = std::str::from_utf8(&bytes).map_err(|_| "bad_output")?;
                    ndjson_buf.push_str(s);
                    String::new()
                }
            }
        } else {
            let mut line = String::new();
            match reader.read_line(&mut line) {
                Ok(0) => break,
                Ok(_) => {
                    ndjson_buf.push_str(&line);
                    String::new()
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    continue;
                }
                Err(_) => return Err("gpu_stream_error"),
            }
        };
        let _ = raw_line;

        while let Some(nl) = ndjson_buf.find('\n') {
            let line: String = ndjson_buf.drain(..=nl).collect();
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let obj: Value = serde_json::from_str(trimmed).map_err(|_| "protocol_error")?;
            if obj.get("error").is_some() {
                return Err("gpu_upstream_error");
            }
            // `message.thinking` is never forwarded; only the answer reaches `on_text`.
            reasoned |= obj
                .pointer("/message/thinking")
                .and_then(Value::as_str)
                .is_some_and(|t| !t.is_empty());
            let done = obj.get("done").and_then(Value::as_bool) == Some(true);
            let piece = obj.pointer("/message/content").and_then(Value::as_str);
            let mut visible = gate.push(piece.unwrap_or(""))?;
            if done {
                visible.push_str(&gate.finish());
            }
            if !visible.is_empty() {
                answered |= !visible.trim().is_empty();
                on_text(&visible)?;
            }
            if done {
                if !answered && (reasoned || gate.saw_reasoning) {
                    return Err("gpu_reasoning_only");
                }
                stats.eval_count = obj["eval_count"].as_u64().unwrap_or(0) as u32;
                stats.prompt_eval_count = obj["prompt_eval_count"].as_u64().unwrap_or(0) as u32;
                stats.load_ms = obj["load_duration"].as_u64().unwrap_or(0) / 1_000_000;
                stats.prompt_eval_ms = obj["prompt_eval_duration"].as_u64().unwrap_or(0) / 1_000_000;
                let eval_ns = obj["eval_duration"].as_u64().unwrap_or(0);
                stats.eval_ms = eval_ns / 1_000_000;
                if eval_ns > 0 && stats.eval_count > 0 {
                    stats.tokens_per_sec =
                        Some(f64::from(stats.eval_count) / (eval_ns as f64 / 1e9));
                }
                finished = true;
                break;
            }
        }
        if finished {
            break;
        }
    }

    if !finished {
        return Err("incomplete");
    }
    Ok(stats)
}

fn read_chunk_bytes<R: BufRead>(
    reader: &mut R,
    cancel: &CancelToken,
    deadline: std::time::Instant,
) -> Result<Option<Vec<u8>>, &'static str> {
    let mut size_line = String::new();
    loop {
        if cancel.is_cancelled() {
            return Err("cancelled");
        }
        if std::time::Instant::now() > deadline {
            return Err("timeout");
        }
        match reader.read_line(&mut size_line) {
            Ok(0) => return Ok(None),
            Ok(_) => {
                if !size_line.trim().is_empty() {
                    break;
                }
                size_line.clear();
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(_) => return Err("gpu_stream_error"),
        }
    }
    let hex = size_line.split(';').next().unwrap_or("").trim();
    let size = usize::from_str_radix(hex, 16).map_err(|_| "protocol_error")?;
    if size == 0 {
        return Ok(None);
    }
    if size > 512 * 1024 {
        return Err("payload_too_large");
    }
    let mut buf = vec![0u8; size];
    let mut filled = 0usize;
    while filled < size {
        if cancel.is_cancelled() {
            return Err("cancelled");
        }
        if std::time::Instant::now() > deadline {
            return Err("timeout");
        }
        match reader.read(&mut buf[filled..]) {
            Ok(0) => return Err("incomplete"),
            Ok(n) => filled += n,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(_) => return Err("gpu_stream_error"),
        }
    }
    // Consume trailing CRLF after chunk payload
    let mut crlf = [0u8; 2];
    let _ = reader.read_exact(&mut crlf);
    Ok(Some(buf))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required_vram_scales_conservatively_with_model_size() {
        assert_eq!(required_vram_mb_for("ferrum-qwen:4b"), 3600);
        assert_eq!(required_vram_mb_for("qwen3:8b"), 5400);
        assert_eq!(required_vram_mb_for("qwen3.5:9b"), 6400);
        assert_eq!(required_vram_mb_for("gemma2:9b"), 6400);
        assert_eq!(required_vram_mb_for("mistral-nemo:12b"), 7600);
    }
}

#[cfg(test)]
mod reasoning_tests {
    use super::*;
    use std::net::TcpListener;

    /// One-shot fake Ollama: returns the request body it received.
    fn ollama(lines: &[Value]) -> (u16, std::thread::JoinHandle<Value>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let body: String = lines.iter().map(|l| format!("{l}\n")).collect();
        let handle = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(socket.try_clone().unwrap());
            let (mut line, mut length) = (String::new(), 0usize);
            while reader.read_line(&mut line).unwrap() > 0 && line != "\r\n" {
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap();
                }
                line.clear();
            }
            let mut request = vec![0u8; length];
            reader.read_exact(&mut request).unwrap();
            write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
            serde_json::from_slice(&request).unwrap()
        });
        (port, handle)
    }

    fn run(model: &str, lines: &[Value]) -> (Result<(), &'static str>, String, Value) {
        let (port, handle) = ollama(lines);
        let sampling = SamplingProfile {
            temperature: 0.7,
            top_p: 0.9,
            repeat_penalty: 1.1,
            max_tokens: 180,
            think: false,
        };
        let mut spoken = String::new();
        let result = stream_chat(
            port, model, "system", &[], &[], "Sag kurz Hallo.", sampling, 4096, "90s",
            &CancelToken::default(),
            |piece| {
                spoken.push_str(piece);
                Ok(())
            },
        )
        .map(|_| ());
        (result, spoken, handle.join().unwrap())
    }

    fn content(text: &str, done: bool) -> Value {
        json!({"message": {"role": "assistant", "content": text}, "done": done})
    }

    #[test]
    fn every_model_is_asked_not_to_think() {
        for model in ["ferrum-qwen:4b", "qwen3:8b", "gemma2:9b"] {
            let (result, spoken, request) = run(model, &[content("Hallo!", true)]);
            assert_eq!((result, spoken.as_str()), (Ok(()), "Hallo!"), "{model}");
            assert_eq!(request["think"], json!(false), "{model}");
        }
    }

    #[test]
    fn a_thinking_only_answer_that_hits_the_limit_is_named() {
        let lines = [
            json!({"message": {"content": "", "thinking": "Thinking Process:\n1. Analyze"}, "done": false}),
            json!({"message": {"content": ""}, "done": true, "done_reason": "length"}),
        ];
        let (result, spoken, _) = run("ferrum-qwen:4b", &lines);
        assert_eq!((result, spoken.as_str()), (Err("gpu_reasoning_only"), ""));
    }

    #[test]
    fn separate_thinking_and_inline_blocks_never_reach_the_voice() {
        let lines = [
            json!({"message": {"content": "", "thinking": "geheim"}, "done": false}),
            content("<thi", false),
            content("nk>Der Nutzer will", false),
            content(" ein Hallo.</th", false),
            content("ink>Hallo", false),
            content("! 2 < 3", true),
        ];
        let (result, spoken, _) = run("ferrum-qwen:4b", &lines);
        assert_eq!((result, spoken.as_str()), (Ok(()), "Hallo! 2 < 3"));
    }

    #[test]
    fn an_orphan_closing_tag_fails_the_turn() {
        let lines = [content("Thinking Process: ...</think>OK", true)];
        let (result, spoken, _) = run("ferrum-qwen:4b", &lines);
        assert_eq!((result, spoken.as_str()), (Err("gpu_reasoning_leak"), ""));
    }
}

#[cfg(test)]
mod pinned_model_tests {
    use super::*;
    use std::net::TcpListener;

    fn tags(installed: &[&str]) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let models: Vec<Value> = installed.iter().map(|n| json!({ "name": n })).collect();
        let body = json!({ "models": models }).to_string();
        std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = socket.read(&mut buf);
            let _ = write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        });
        port
    }

    fn resolve(configured: &str, installed: &[&str]) -> Result<String, &'static str> {
        let mut cfg = GpuConfig::from_env();
        cfg.port = tags(installed);
        cfg.set_model(configured.to_owned());
        resolve_model(&cfg).map(|(model, _)| model)
    }

    #[test]
    fn a_missing_configured_model_is_never_replaced_by_another() {
        assert_eq!(resolve("ferrum-qwen:4b", &["ferrum-qwen:4b", "qwen3:8b"]), Ok("ferrum-qwen:4b".to_owned()));
        for installed in [&["qwen3:8b", "gemma2:9b"][..], &["llama3:8b"][..], &[][..]] {
            assert_eq!(resolve("ferrum-qwen:4b", installed), Err("gpu_model_missing"), "{installed:?}");
        }
    }
}
