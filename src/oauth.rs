use anyhow::{Context, Result, anyhow};
use reqwest::header::CONTENT_TYPE;
use serde::Deserialize;
use std::collections::HashMap;
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use uuid::Uuid;

pub const SOUNDCLOUD_AUTH_URL: &str = "https://secure.soundcloud.com/authorize";
pub const SOUNDCLOUD_TOKEN_URL: &str = "https://secure.soundcloud.com/oauth/token";
pub const SOUNDCLOUD_SIGNIN_URL: &str = "https://soundcloud.com/signin";
pub const SOUNDCLOUD_APPS_URL: &str = "https://soundcloud.com/you/apps";

#[derive(Debug, Clone)]
pub struct OAuthTokenSet {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
}

pub fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn open_in_browser(url: &str) -> Result<()> {
    #[cfg(target_os = "linux")]
    let mut cmd = {
        let mut c = Command::new("xdg-open");
        c.arg(url);
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = Command::new("open");
        c.arg(url);
        c
    };
    #[cfg(target_os = "windows")]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut c = Command::new("rundll32");
        c.args(["url.dll,FileProtocolHandler", url]);
        c.creation_flags(CREATE_NO_WINDOW);
        c
    };

    cmd.spawn()
        .context("Failed to launch system browser")?;
    Ok(())
}

pub fn generate_pkce_pair() -> (String, String) {
    let verifier = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let challenge = base64url_encode(&sha256(verifier.as_bytes()));
    (verifier, challenge)
}

pub fn generate_state() -> String {
    Uuid::new_v4().simple().to_string()
}

pub fn build_authorize_url(
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    code_challenge: &str,
) -> String {
    format!(
        "{SOUNDCLOUD_AUTH_URL}?response_type=code&client_id={}&redirect_uri={}&state={}&code_challenge={}&code_challenge_method=S256",
        urlencoding::encode(client_id),
        urlencoding::encode(redirect_uri),
        urlencoding::encode(state),
        urlencoding::encode(code_challenge),
    )
}

fn parse_redirect_endpoint(redirect_uri: &str) -> Result<(String, u16, String)> {
    let without_scheme = redirect_uri
        .strip_prefix("http://")
        .ok_or_else(|| anyhow!("Redirect URI must start with http:// for local callback"))?;
    let (host_port, path_part) = match without_scheme.split_once('/') {
        Some((hp, p)) => (hp, format!("/{p}")),
        None => (without_scheme, "/".to_string()),
    };
    let (host, port_str) = host_port
        .rsplit_once(':')
        .ok_or_else(|| anyhow!("Redirect URI must include a port (e.g. http://127.0.0.1:42069/callback)"))?;
    let port: u16 = port_str
        .parse()
        .context("Invalid port in Redirect URI")?;
    let bind_host = match host {
        "localhost" => "127.0.0.1",
        other => other,
    };
    Ok((bind_host.to_string(), port, path_part))
}

fn parse_query_params(query: &str) -> HashMap<String, String> {
    query
        .split('&')
        .filter_map(|pair| {
            let (k, v) = pair.split_once('=')?;
            let key = urlencoding::decode(k).ok()?.into_owned();
            let val = urlencoding::decode(&v.replace('+', "%20")).ok()?.into_owned();
            Some((key, val))
        })
        .collect()
}

pub async fn run_pkce_login(
    http: &reqwest::Client,
    client_id: &str,
    client_secret: Option<&str>,
    redirect_uri: &str,
    mut cancel_rx: oneshot::Receiver<()>,
) -> Result<OAuthTokenSet> {
    let client_id = client_id.trim();
    if client_id.is_empty() {
        return Err(anyhow!("OAuth Client ID is required"));
    }
    let redirect_uri = redirect_uri.trim();
    let (bind_host, port, expected_path) = parse_redirect_endpoint(redirect_uri)?;
    let listener = TcpListener::bind((bind_host.as_str(), port))
        .await
        .with_context(|| format!("Failed to listen on {bind_host}:{port}"))?;
    let ipv6_listener = if bind_host == "127.0.0.1" {
        TcpListener::bind(("::1", port)).await.ok()
    } else {
        None
    };

    let (verifier, challenge) = generate_pkce_pair();
    let state = generate_state();
    let auth_url = build_authorize_url(client_id, redirect_uri, &state, &challenge);

    open_in_browser(&auth_url)?;

    let timeout = tokio::time::sleep(Duration::from_secs(300));
    tokio::pin!(timeout);

    let code = loop {
        let mut stream = tokio::select! {
            _ = &mut cancel_rx => {
                return Err(anyhow!("Sign-in cancelled"));
            }
            _ = &mut timeout => {
                return Err(anyhow!("Sign-in timed out waiting for browser callback"));
            }
            accepted = listener.accept() => {
                accepted.context("OAuth callback accept failed")?.0
            }
            accepted = async {
                match ipv6_listener.as_ref() {
                    Some(l) => l.accept().await,
                    None => std::future::pending().await,
                }
            } => {
                accepted.context("OAuth callback accept failed")?.0
            }
        };

        let mut buf = [0u8; 8192];
        let n = stream.read(&mut buf).await.unwrap_or(0);
        if n == 0 {
            continue;
        }
        let req_text = String::from_utf8_lossy(&buf[..n]);
        let first_line = req_text.lines().next().unwrap_or("");
        let target = first_line.split_whitespace().nth(1).unwrap_or("/");
        let (path, query) = target.split_once('?').unwrap_or((target, ""));

        if path != expected_path {
            let _ = send_html_response(&mut stream, "404 Not Found", "Soundrust", "Unexpected callback path.").await;
            continue;
        }

        let params = parse_query_params(query);
        if let Some(err) = params.get("error") {
            let desc = params.get("error_description").map(String::as_str).unwrap_or(err);
            let _ = send_html_response(&mut stream, "400 Bad Request", "Authorization failed", desc).await;
            return Err(anyhow!("SoundCloud authorization failed: {desc}"));
        }

        let Some(returned_state) = params.get("state") else {
            let _ = send_html_response(&mut stream, "400 Bad Request", "Invalid callback", "Missing OAuth state parameter.").await;
            continue;
        };
        if returned_state != &state {
            let _ = send_html_response(&mut stream, "400 Bad Request", "Invalid state", "OAuth state mismatch. Please retry from Soundrust.").await;
            return Err(anyhow!("OAuth state mismatch"));
        }

        let Some(code) = params.get("code").cloned() else {
            let _ = send_html_response(&mut stream, "400 Bad Request", "Invalid callback", "Missing authorization code.").await;
            return Err(anyhow!("Missing authorization code in callback"));
        };

        let _ = send_html_response(
            &mut stream,
            "200 OK",
            "Connected to Soundrust",
            "You can close this tab and return to Soundrust.",
        )
        .await;
        break code;
    };

    exchange_authorization_code(http, client_id, client_secret, redirect_uri, &code, &verifier).await
}

async fn send_html_response(
    stream: &mut tokio::net::TcpStream,
    status: &str,
    title: &str,
    message: &str,
) -> std::io::Result<()> {
    let safe_title = escape_html(title);
    let safe_msg = escape_html(message);
    let body = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{safe_title}</title>\
        <style>body{{margin:0;min-height:100vh;display:grid;place-items:center;background:#09090d;\
        color:#f3f4f8;font-family:system-ui,-apple-system,sans-serif}}\
        .card{{background:#14141c;border:1px solid #2c2c38;border-radius:16px;padding:32px 36px;\
        max-width:420px;text-align:center}}\
        h1{{margin:0 0 10px;font-size:22px;color:#ff6a1f}}p{{margin:0;color:#a1a6b8;line-height:1.5}}</style>\
        </head><body><div class=\"card\"><h1>{safe_title}</h1><p>{safe_msg}</p></div></body></html>"
    );
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(resp.as_bytes()).await?;
    stream.flush().await
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

async fn exchange_authorization_code(
    http: &reqwest::Client,
    client_id: &str,
    client_secret: Option<&str>,
    redirect_uri: &str,
    code: &str,
    code_verifier: &str,
) -> Result<OAuthTokenSet> {
    let mut parts = vec![
        format!("grant_type=authorization_code"),
        format!("client_id={}", urlencoding::encode(client_id)),
        format!("redirect_uri={}", urlencoding::encode(redirect_uri)),
        format!("code={}", urlencoding::encode(code)),
        format!("code_verifier={}", urlencoding::encode(code_verifier)),
    ];
    if let Some(secret) = client_secret.map(str::trim).filter(|s| !s.is_empty()) {
        parts.push(format!("client_secret={}", urlencoding::encode(secret)));
    }
    let body = parts.join("&");

    request_token(http, body).await
}

pub async fn refresh_oauth_token(
    http: &reqwest::Client,
    client_id: &str,
    client_secret: Option<&str>,
    refresh_token: &str,
) -> Result<OAuthTokenSet> {
    let mut parts = vec![
        format!("grant_type=refresh_token"),
        format!("client_id={}", urlencoding::encode(client_id.trim())),
        format!("refresh_token={}", urlencoding::encode(refresh_token.trim())),
    ];
    if let Some(secret) = client_secret.map(str::trim).filter(|s| !s.is_empty()) {
        parts.push(format!("client_secret={}", urlencoding::encode(secret)));
    }
    request_token(http, parts.join("&")).await
}

async fn request_token(http: &reqwest::Client, form_body: String) -> Result<OAuthTokenSet> {
    let resp = http
        .post(SOUNDCLOUD_TOKEN_URL)
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(form_body)
        .send()
        .await
        .context("Failed to contact SoundCloud token endpoint")?;

    let status = resp.status();
    if !status.is_success() {
        let text = resp.text().await.unwrap_or_default();
        let detail = text.chars().take(240).collect::<String>();
        return Err(anyhow!("SoundCloud OAuth token error HTTP {status}: {detail}"));
    }

    let parsed: TokenResponse = resp
        .json()
        .await
        .context("Invalid JSON from SoundCloud token endpoint")?;
    let expires_at = parsed.expires_in.map(|secs| unix_now_secs().saturating_add(secs));

    Ok(OAuthTokenSet {
        access_token: parsed.access_token,
        refresh_token: parsed.refresh_token,
        expires_at,
    })
}

fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];

    let bit_len = (data.len() as u64) * 8;
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn base64url_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((input.len() * 4).div_ceil(3));
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_s256_rfc7636_vector() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let challenge = base64url_encode(&sha256(verifier.as_bytes()));
        assert_eq!(challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn parse_redirect_uri_valid() {
        let (host, port, path) = parse_redirect_endpoint("http://127.0.0.1:42069/callback").unwrap();
        assert_eq!(host, "127.0.0.1");
        assert_eq!(port, 42069);
        assert_eq!(path, "/callback");
    }

    #[test]
    fn query_params_decode() {
        let p = parse_query_params("code=abc+123&state=xyz%21");
        assert_eq!(p.get("code").map(String::as_str), Some("abc 123"));
        assert_eq!(p.get("state").map(String::as_str), Some("xyz!"));
    }
}
