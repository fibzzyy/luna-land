use serde_json::{Value, json};

pub const AI_PROVIDERS: [&str; 4] = ["gemini", "groq", "openai", "openrouter"];

pub fn normalize_provider(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "groq" => "groq",
        "openai" | "gpt" => "openai",
        "openrouter" | "or" => "openrouter",
        _ => "gemini",
    }
}

pub fn next_provider(raw: &str) -> &'static str {
    let cur = normalize_provider(raw);
    let idx = AI_PROVIDERS.iter().position(|&p| p == cur).unwrap_or(0);
    AI_PROVIDERS[(idx + 1) % AI_PROVIDERS.len()]
}

pub fn provider_label(raw: &str) -> &'static str {
    match normalize_provider(raw) {
        "groq" => "Groq",
        "openai" => "OpenAI",
        "openrouter" => "OpenRouter",
        _ => "Gemini",
    }
}

pub const GEMINI_FALLBACK_MODELS: [&str; 4] = [
    "gemini-3.1-flash-lite-preview",
    "gemini-flash-lite-latest",
    "gemini-3.5-flash-lite",
    "gemini-flash-latest",
];

pub fn default_model(raw: &str) -> &'static str {
    match normalize_provider(raw) {
        "groq" => "llama-3.3-70b-versatile",
        "openai" => "gpt-4o-mini",
        "openrouter" => "openrouter/auto",
        _ => GEMINI_FALLBACK_MODELS[0],
    }
}

pub fn provider_key_url(raw: &str) -> &'static str {
    match normalize_provider(raw) {
        "groq" => "https://console.groq.com/keys",
        "openai" => "https://platform.openai.com/api-keys",
        "openrouter" => "https://openrouter.ai/keys",
        _ => "https://aistudio.google.com/apikey",
    }
}

pub fn mask_api_key(key: &str) -> String {
    let trimmed = key.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 8 {
        return "••••••".to_string();
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 3..].iter().collect();
    format!("{head}••••{tail}")
}

fn system_prompt(en: bool) -> &'static str {
    if en {
        "You are a concise, helpful assistant inside Luna Land Dynamic Island on Windows. Answer directly in clear plain text (avoid heavy markdown symbols like ** or ###). Keep answers crisp and easy to read."
    } else {
        "Kamu asisten singkat dan jelas di dalam Luna Land Dynamic Island Windows. Jawab langsung dalam bahasa Indonesia yang natural dan teks polos yang rapi (hindari simbol markdown berlebihan seperti ** atau ###). Buat padat dan mudah dibaca."
    }
}

fn validate_api_key(key: &str) -> Result<&str, String> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return Err("API key is empty.".into());
    }
    if trimmed.len() > 512 || !trimmed.bytes().all(|b| (0x21..=0x7E).contains(&b)) {
        return Err("API key contains invalid characters.".into());
    }
    Ok(trimmed)
}

fn validate_model_name<'a>(provider: &str, custom_model: &'a str) -> Result<&'a str, String> {
    let trimmed = custom_model.trim();
    if trimmed.is_empty() {
        return Ok(default_model(provider));
    }
    if trimmed.len() > 128 || trimmed.contains("..") || trimmed.contains('?') || trimmed.contains('#') {
        return Err("Invalid AI model name.".into());
    }
    let valid = if normalize_provider(provider) == "gemini" {
        trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    } else {
        trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'/' | b':'))
    };
    if !valid {
        return Err("Invalid AI model name.".into());
    }
    Ok(trimmed)
}

fn build_request_spec(
    provider: &str,
    api_key: &str,
    custom_model: &str,
    history: &[(bool, String)],
    en: bool,
    fast_no_think: bool,
) -> Result<(&'static str, String, Vec<(String, String)>, Vec<u8>), String> {
    let prov = normalize_provider(provider);
    let key = validate_api_key(api_key)?;
    let model = validate_model_name(prov, custom_model)?;
    let sys = system_prompt(en);
    let mut slice_start = history.len().saturating_sub(10);
    while slice_start < history.len() && !history[slice_start].0 {
        slice_start += 1;
    }
    let recent = &history[slice_start..];

    if prov == "gemini" {
        let path = format!("/v1beta/models/{model}:generateContent");
        let gen_cfg = if fast_no_think {
            json!({
                "temperature": 0.4,
                "maxOutputTokens": 450,
                "thinkingConfig": { "thinkingBudget": 0 }
            })
        } else {
            json!({
                "temperature": 0.4,
                "maxOutputTokens": 1500
            })
        };
        let contents: Vec<Value> = recent
            .iter()
            .map(|(is_user, txt)| {
                json!({
                    "role": if *is_user { "user" } else { "model" },
                    "parts": [{ "text": txt }]
                })
            })
            .collect();
        let body = json!({
            "system_instruction": { "parts": [{ "text": sys }] },
            "contents": contents,
            "generationConfig": gen_cfg
        });
        let headers = vec![
            ("Content-Type".into(), "application/json".into()),
            ("x-goog-api-key".into(), key.to_string()),
        ];
        Ok((
            "generativelanguage.googleapis.com",
            path,
            headers,
            serde_json::to_vec(&body).unwrap_or_default(),
        ))
    } else {
        let (host, path) = match prov {
            "groq" => ("api.groq.com", "/openai/v1/chat/completions".to_string()),
            "openrouter" => ("openrouter.ai", "/api/v1/chat/completions".to_string()),
            _ => ("api.openai.com", "/v1/chat/completions".to_string()),
        };
        let mut messages = Vec::with_capacity(recent.len() + 1);
        messages.push(json!({ "role": "system", "content": sys }));
        for (is_user, txt) in recent {
            messages.push(json!({
                "role": if *is_user { "user" } else { "assistant" },
                "content": txt
            }));
        }
        let body = json!({
            "model": model,
            "messages": messages,
            "temperature": 0.4,
            "max_tokens": 450
        });
        let mut headers = vec![
            ("Content-Type".into(), "application/json".into()),
            ("Authorization".into(), format!("Bearer {key}")),
        ];
        if prov == "openrouter" {
            headers.push(("HTTP-Referer".into(), "https://lunare.web.id/luna-land".into()));
            headers.push(("X-Title".into(), "Luna Land".into()));
        }
        Ok((host, path, headers, serde_json::to_vec(&body).unwrap_or_default()))
    }
}

fn redact_secret(msg: &str, api_key: &str) -> String {
    let k = api_key.trim();
    if k.len() >= 8 {
        msg.replace(k, "[REDACTED]")
    } else {
        msg.to_string()
    }
}

fn parse_provider_response(provider: &str, status: u32, raw: &[u8], en: bool) -> Result<String, String> {
    let parsed: Result<Value, _> = serde_json::from_slice(raw);
    if !(200..300).contains(&status) {
        if status == 401 || status == 403 {
            return Err(if en {
                "Invalid API key or permission denied."
            } else {
                "API key tidak valid atau ditolak."
            }
            .into());
        }
        if status == 429 {
            return Err(if en {
                "Rate limit reached. Try again in a moment."
            } else {
                "Limit API tercapai. Coba beberapa detik lagi."
            }
            .into());
        }
        if let Ok(v) = &parsed {
            if let Some(msg) = v
                .pointer("/error/message")
                .and_then(|m| m.as_str())
                .or_else(|| v.pointer("/message").and_then(|m| m.as_str()))
            {
                let short: String = msg.trim().chars().take(120).collect();
                return Err(format!("HTTP {status}: {short}"));
            }
        }
        return Err(format!("HTTP {status}"));
    }

    let val = parsed.map_err(|_| {
        if en {
            "Invalid JSON response from AI provider."
        } else {
            "Respon JSON dari AI tidak valid."
        }
        .to_string()
    })?;

    let text = if normalize_provider(provider) == "gemini" {
        val.pointer("/candidates/0/content/parts")
            .and_then(|p| p.as_array())
            .map(|parts| {
                parts
                    .iter()
                    .filter(|p| p.get("thought").and_then(|b| b.as_bool()) != Some(true))
                    .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
                    .collect::<Vec<_>>()
                    .join("")
            })
            .unwrap_or_default()
    } else {
        val.pointer("/choices/0/message/content")
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .to_string()
    };

    let cleaned = clean_answer_text(&text);
    if cleaned.is_empty() {
        return Err(if en {
            "AI returned an empty answer."
        } else {
            "AI mengembalikan jawaban kosong."
        }
        .into());
    }
    Ok(cleaned)
}

fn clean_answer_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for line in raw.replace("\r\n", "\n").replace('\r', "\n").lines() {
        let trimmed = line.trim_start_matches('#').trim_start();
        let no_bold = trimmed.replace("**", "");
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&no_bold);
    }
    out.trim().to_string()
}

#[cfg(windows)]
fn https_post_json(
    host: &str,
    path: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> Result<(u32, Vec<u8>), String> {
    use windows_sys::Win32::Networking::WinHttp::{
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE,
        WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
        WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen,
        WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData,
        WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    struct H(*mut core::ffi::c_void);
    impl Drop for H {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }

    unsafe {
        let ua = wide("LunaLand/0.5.0");
        let sess = H(WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        ));
        if sess.0.is_null() {
            return Err("WinHttpOpen failed".into());
        }
        let _ = WinHttpSetTimeouts(sess.0, 8_000, 10_000, 12_000, 18_000);

        let host_w = wide(host);
        let conn = H(WinHttpConnect(sess.0, host_w.as_ptr(), 443, 0));
        if conn.0.is_null() {
            return Err("WinHttpConnect failed".into());
        }

        let verb_w = wide("POST");
        let path_w = wide(path);
        let req = H(WinHttpOpenRequest(
            conn.0,
            verb_w.as_ptr(),
            path_w.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ));
        if req.0.is_null() {
            return Err("WinHttpOpenRequest failed".into());
        }

        let mut hdr_block = String::new();
        for (k, v) in headers {
            if k.contains(['\r', '\n', '\0']) || v.contains(['\r', '\n', '\0']) {
                return Err("Invalid HTTP header character.".into());
            }
            hdr_block.push_str(k);
            hdr_block.push_str(": ");
            hdr_block.push_str(v);
            hdr_block.push_str("\r\n");
        }
        if !hdr_block.is_empty() {
            let hdr_w: Vec<u16> = hdr_block.encode_utf16().collect();
            if WinHttpAddRequestHeaders(
                req.0,
                hdr_w.as_ptr(),
                hdr_w.len() as u32,
                WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
            ) == 0
            {
                return Err("Failed setting HTTP request headers.".into());
            }
        }

        let ok = WinHttpSendRequest(
            req.0,
            std::ptr::null(),
            0,
            body.as_ptr() as *const core::ffi::c_void,
            body.len() as u32,
            body.len() as u32,
            0,
        );
        if ok == 0 {
            return Err("Network request failed. Check internet connection.".into());
        }
        if WinHttpReceiveResponse(req.0, std::ptr::null_mut()) == 0 {
            return Err("No response from AI provider.".into());
        }

        let mut status: u32 = 0;
        let mut status_sz = std::mem::size_of::<u32>() as u32;
        let _ = WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            &mut status as *mut u32 as *mut core::ffi::c_void,
            &mut status_sz,
            std::ptr::null_mut(),
        );

        let mut resp = Vec::with_capacity(4096);
        const MAX_RESP: usize = 512 * 1024;
        loop {
            let mut avail: u32 = 0;
            if WinHttpQueryDataAvailable(req.0, &mut avail) == 0 || avail == 0 {
                break;
            }
            let take = (avail as usize).min(MAX_RESP.saturating_sub(resp.len()));
            if take == 0 {
                break;
            }
            let mut chunk = vec![0u8; take];
            let mut read: u32 = 0;
            if WinHttpReadData(
                req.0,
                chunk.as_mut_ptr() as *mut core::ffi::c_void,
                take as u32,
                &mut read,
            ) == 0
                || read == 0
            {
                break;
            }
            resp.extend_from_slice(&chunk[..read as usize]);
        }
        Ok((status, resp))
    }
}

#[cfg(windows)]
pub fn ask_ai_chat(
    provider: &str,
    api_key: &str,
    custom_model: &str,
    history: &[(bool, String)],
    en: bool,
) -> Result<String, String> {
    if api_key.trim().is_empty() {
        return Err(if en {
            "Paste your API key first."
        } else {
            "Tempel API key kamu dulu."
        }
        .into());
    }
    if history.is_empty() {
        return Err(if en {
            "Type a question first."
        } else {
            "Ketik pertanyaan dulu."
        }
        .into());
    }
    let prov = normalize_provider(provider);
    if prov == "gemini" && custom_model.trim().is_empty() {
        let mut last_err = String::new();
        for model in GEMINI_FALLBACK_MODELS {
            let (host, path, headers, body) =
                build_request_spec(prov, api_key, model, history, en, true)?;
            let (status, raw) = match https_post_json(host, &path, &headers, &body) {
                Ok(pair) => pair,
                Err(e) => {
                    last_err = redact_secret(&e, api_key);
                    continue;
                }
            };
            let parsed = parse_provider_response(prov, status, &raw, en)
                .map_err(|e| redact_secret(&e, api_key));
            if status == 400
                && parsed
                    .as_ref()
                    .err()
                    .is_some_and(|e| e.to_ascii_lowercase().contains("thinking"))
            {
                let (h2, p2, hdr2, b2) =
                    build_request_spec(prov, api_key, model, history, en, false)?;
                let (st2, r2) = match https_post_json(h2, &p2, &hdr2, &b2) {
                    Ok(pair) => pair,
                    Err(e) => {
                        last_err = redact_secret(&e, api_key);
                        continue;
                    }
                };
                match parse_provider_response(prov, st2, &r2, en).map_err(|e| redact_secret(&e, api_key)) {
                    Ok(ans) => return Ok(ans),
                    Err(e) if matches!(st2, 404 | 429 | 500 | 502 | 503 | 504) => {
                        last_err = e;
                        continue;
                    }
                    Err(e) => return Err(e),
                }
            }
            match parsed {
                Ok(ans) => return Ok(ans),
                Err(e) if matches!(status, 404 | 429 | 500 | 502 | 503 | 504) => {
                    last_err = e;
                    continue;
                }
                Err(e) => return Err(e),
            }
        }
        return Err(if last_err.is_empty() {
            "No compatible Gemini model found.".into()
        } else {
            last_err
        });
    }
    let (host, path, headers, body) =
        build_request_spec(prov, api_key, custom_model, history, en, true)?;
    let (status, raw) = https_post_json(host, &path, &headers, &body)?;
    let parsed = parse_provider_response(prov, status, &raw, en).map_err(|e| redact_secret(&e, api_key));
    if prov == "gemini" && status == 400 && parsed.as_ref().is_err_and(|e| e.to_ascii_lowercase().contains("thinking")) {
        let (h2, p2, hd2, b2) = build_request_spec(prov, api_key, custom_model, history, en, false)?;
        let (st2, r2) = https_post_json(h2, &p2, &hd2, &b2)?;
        return parse_provider_response(prov, st2, &r2, en).map_err(|e| redact_secret(&e, api_key));
    }
    parsed
}

#[cfg(not(windows))]
pub fn ask_ai_chat(
    _provider: &str,
    _api_key: &str,
    _custom_model: &str,
    _history: &[(bool, String)],
    _en: bool,
) -> Result<String, String> {
    Err("BYOK AI uses Windows WinHTTP".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_api_key_without_leaking_secret() {
        assert_eq!(mask_api_key("AIzaSyD1234567890xyz"), "AIza••••xyz");
        assert_eq!(mask_api_key("short"), "••••••");
    }

    #[test]
    fn parses_gemini_and_openai_responses_cleanly() {
        let gem = br####"{"candidates":[{"content":{"parts":[{"text":"### Ringkasan\n**Inti:** Aman bro."}]}}]}"####;
        let out = parse_provider_response("gemini", 200, gem, false).unwrap();
        assert_eq!(out, "Ringkasan\nInti: Aman bro.");

        let oai = br#"{"choices":[{"message":{"content":"**OK** siap jalan."}}]}"#;
        let out2 = parse_provider_response("groq", 200, oai, false).unwrap();
        assert_eq!(out2, "OK siap jalan.");

        let err = br#"{"error":{"message":"API key not valid"}}"#;
        let e = parse_provider_response("gemini", 400, err, false).unwrap_err();
        assert!(e.contains("API key not valid"));

        // Verify Gemini CoT thought parts are excluded
        let gem_thought = br#"{"candidates":[{"content":{"parts":[{"thought":true,"text":"secret reasoning"},{"text":"Final answer."}]}}]}"#;
        assert_eq!(parse_provider_response("gemini", 200, gem_thought, true).unwrap(), "Final answer.");

        // Verify Turn #6+ (11 messages) never starts Gemini contents with role == "model"
        let mut hist = Vec::new();
        for i in 0..6 {
            hist.push((true, format!("q{i}")));
            if i < 5 {
                hist.push((false, format!("a{i}")));
            }
        }
        assert_eq!(hist.len(), 11);
        let (_, _, _, body) = build_request_spec("gemini", "AIzaSyTestKey12345678", "", &hist, true, true).unwrap();
        let v: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["contents"][0]["role"].as_str(), Some("user"));
    }
}
