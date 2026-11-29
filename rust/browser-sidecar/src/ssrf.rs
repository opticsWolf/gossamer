//! SSRF-safe egress for the browser sidecar.
//!
//! `browser_oxide` supports an HTTP CONNECT proxy. We start a loopback-only
//! proxy and make it the browser's only egress route. Every CONNECT target is
//! resolved here, checked against the public-address policy, and connected by
//! the validated IP rather than by hostname. That pins DNS and prevents
//! rebinding between validation and connect.
//!
//! The proxy is deliberately fail-closed: an invalid request, a private
//! address, an unsupported port, or a failed target connection returns an
//! HTTP error and closes the tunnel. `browser_oxide` also treats an invalid
//! proxy URL as "direct"; [`SsrfProxy::start`] rejects an inherited
//! `BROWSER_OXIDE_PROXY` so that fallback cannot be triggered from the
//! environment.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::{Read, Write};
use std::net::{
    IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs,
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::thread;
use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};

const MAX_HEADER_BYTES: usize = 8 * 1024;
const MAX_CONNECTIONS: usize = 64;
const HEADER_TIMEOUT: Duration = Duration::from_secs(5);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Browser traffic is limited to ordinary web ports. This keeps the policy
/// predictable and blocks scanner-style access to arbitrary services.
const ALLOWED_PORTS: &[u16] = &[80, 443];

/// A running loopback CONNECT proxy.
pub struct SsrfProxy {
    url: String,
}

impl SsrfProxy {
    /// Start the proxy and return its authenticated URL.
    ///
    /// The listener is bound to an ephemeral loopback port and runs for the
    /// lifetime of the sidecar process (the process is one-shot).
    pub fn start() -> Result<Self, String> {
        // `browser_oxide` lets this variable override `profile.proxy`. If it
        // is present, a bad value makes the engine run direct rather than
        // fail. The sidecar owns the browser proxy; refuse to run with an
        // inherited override.
        if std::env::var_os("BROWSER_OXIDE_PROXY").is_some_and(|value| !value.is_empty()) {
            return Err(
                "BROWSER_OXIDE_PROXY is set; gossamer manages browser egress and refuses \
                 an inherited proxy override"
                    .to_string(),
            );
        }

        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .map_err(|error| format!("could not start SSRF proxy listener: {error}"))?;
        let port = listener
            .local_addr()
            .map_err(|error| format!("could not read SSRF proxy address: {error}"))?
            .port();

        let token = random_token();
        let expected_auth = format!("Basic {}", BASE64.encode(format!("gossamer:{token}")));
        let active = Arc::new(AtomicUsize::new(0));
        thread::Builder::new()
            .name("gossamer-ssrf-proxy".to_string())
            .spawn(move || accept_loop(listener, expected_auth, active))
            .map_err(|error| format!("could not start SSRF proxy thread: {error}"))?;

        Ok(Self {
            url: format!("http://gossamer:{token}@127.0.0.1:{port}"),
        })
    }

    /// Authenticated proxy URL for `browser_oxide`'s `profile.proxy`.
    pub fn url(&self) -> &str {
        &self.url
    }
}

fn random_token() -> String {
    // RandomState is seeded from the OS. Two independent instances give 128
    // bits of local-only proxy authentication without adding a dependency.
    let first = RandomState::new().build_hasher().finish();
    let second = RandomState::new().build_hasher().finish();
    format!("{first:016x}{second:016x}")
}

struct ActiveGuard(Arc<AtomicUsize>);

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

fn accept_loop(listener: TcpListener, expected_auth: String, active: Arc<AtomicUsize>) {
    for connection in listener.incoming() {
        let stream = match connection {
            Ok(stream) => stream,
            Err(_) => continue,
        };
        if active.load(Ordering::Acquire) >= MAX_CONNECTIONS {
            let mut stream = stream;
            respond(&mut stream, "503 Service Unavailable", "");
            continue;
        }

        active.fetch_add(1, Ordering::AcqRel);
        let guard = ActiveGuard(Arc::clone(&active));
        let expected_auth = expected_auth.clone();
        let _ = thread::Builder::new()
            .name("gossamer-ssrf-connect".to_string())
            .spawn(move || {
                let mut stream = stream;
                if let Err(error) = handle_client(&mut stream, &expected_auth) {
                    eprintln!("gossamer-browser: SSRF proxy connection rejected: {error}");
                }
                drop(guard);
            });
    }
}

fn handle_client(stream: &mut TcpStream, expected_auth: &str) -> Result<(), String> {
    stream
        .set_read_timeout(Some(HEADER_TIMEOUT))
        .map_err(|error| format!("could not set proxy read timeout: {error}"))?;
    stream
        .set_write_timeout(Some(HEADER_TIMEOUT))
        .map_err(|error| format!("could not set proxy write timeout: {error}"))?;

    let (request_line, headers) = read_headers(stream)?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default();
    let authority = parts.next().unwrap_or_default();
    if method != "CONNECT" || !parts.next().unwrap_or_default().starts_with("HTTP/1.") {
        respond(stream, "405 Method Not Allowed", "");
        return Ok(());
    }

    let supplied_auth = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("proxy-authorization"))
        .map(|(_, value)| value.trim());
    if supplied_auth != Some(expected_auth) {
        respond(
            stream,
            "407 Proxy Authentication Required",
            "Proxy-Authenticate: Basic realm=\"gossamer\"\r\n",
        );
        return Ok(());
    }

    let (host, port) = parse_authority(authority)?;
    if !allowed_port(port) {
        respond(stream, "403 Forbidden", "");
        return Ok(());
    }

    let addresses = match resolve_target(&host, port) {
        Ok(addresses) => addresses,
        Err(error) => {
            eprintln!("gossamer-browser: blocked browser target {authority}: {error}");
            respond(stream, "403 Forbidden", "");
            return Ok(());
        }
    };
    let target = match connect_target(&addresses) {
        Ok(target) => target,
        Err(error) => {
            eprintln!("gossamer-browser: browser target {authority} unreachable: {error}");
            respond(stream, "502 Bad Gateway", "");
            return Ok(());
        }
    };

    stream
        .set_read_timeout(None)
        .map_err(|error| format!("could not clear proxy read timeout: {error}"))?;
    stream
        .set_write_timeout(None)
        .map_err(|error| format!("could not clear proxy write timeout: {error}"))?;
    let _ = stream.set_nodelay(true);
    let _ = target.set_nodelay(true);
    stream
        .write_all(b"HTTP/1.1 200 Connection Established\r\nProxy-Agent: gossamer-ssrf\r\n\r\n")
        .map_err(|error| format!("could not acknowledge proxy tunnel: {error}"))?;
    stream
        .flush()
        .map_err(|error| format!("could not flush proxy tunnel: {error}"))?;

    tunnel(stream, target);
    Ok(())
}

fn read_headers(stream: &mut TcpStream) -> Result<(String, Vec<(String, String)>), String> {
    let mut buffer = Vec::with_capacity(1024);
    let mut chunk = [0_u8; 512];
    loop {
        let read = stream
            .read(&mut chunk)
            .map_err(|error| format!("could not read proxy request: {error}"))?;
        if read == 0 {
            return Err("proxy client closed before request headers".to_string());
        }
        buffer.extend_from_slice(&chunk[..read]);
        if buffer.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
        if buffer.len() > MAX_HEADER_BYTES {
            return Err("proxy request headers too large".to_string());
        }
    }

    let text = String::from_utf8_lossy(&buffer);
    let mut lines = text.split("\r\n");
    let request_line = lines
        .next()
        .filter(|line| !line.is_empty())
        .ok_or_else(|| "empty proxy request".to_string())?
        .to_string();

    let mut headers = Vec::new();
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_string(), value.trim().to_string()));
        }
    }
    Ok((request_line, headers))
}

fn parse_authority(authority: &str) -> Result<(String, u16), String> {
    let authority = authority.trim();
    if authority.is_empty()
        || authority.contains(char::is_whitespace)
        || authority.contains('@')
        || authority.contains('/')
        || authority.contains('?')
        || authority.contains('#')
    {
        return Err("invalid CONNECT authority".to_string());
    }

    let (host, port_text) = if let Some(rest) = authority.strip_prefix('[') {
        let (host, rest) = rest
            .split_once(']')
            .ok_or_else(|| "unterminated IPv6 authority".to_string())?;
        let port_text = rest
            .strip_prefix(':')
            .ok_or_else(|| "missing port in CONNECT authority".to_string())?;
        (host, port_text)
    } else {
        let (host, port_text) = authority
            .rsplit_once(':')
            .ok_or_else(|| "missing port in CONNECT authority".to_string())?;
        // browser_oxide formats IPv6 CONNECT targets without brackets.
        // Accept that shape only when the host is a valid IPv6 literal; the
        // later address policy check still decides whether it is public.
        if host.contains(':') {
            host.parse::<Ipv6Addr>()
                .map_err(|_| "invalid IPv6 CONNECT authority".to_string())?;
        }
        (host, port_text)
    };

    if host.is_empty() || port_text.is_empty() {
        return Err("empty host or port in CONNECT authority".to_string());
    }
    let port = port_text
        .parse::<u16>()
        .map_err(|_| "invalid port in CONNECT authority".to_string())?;
    if port == 0 {
        return Err("port 0 is not allowed".to_string());
    }
    Ok((host.to_string(), port))
}

fn allowed_port(port: u16) -> bool {
    ALLOWED_PORTS.contains(&port)
}

fn resolve_target(host: &str, port: u16) -> Result<Vec<SocketAddr>, String> {
    let mut addresses = Vec::new();
    if let Ok(ip) = host.parse::<IpAddr>() {
        addresses.push(SocketAddr::new(ip, port));
    } else {
        let resolved = (host, port)
            .to_socket_addrs()
            .map_err(|error| format!("DNS resolution failed: {error}"))?;
        addresses.extend(resolved);
    }

    addresses.sort();
    addresses.dedup();
    if addresses.is_empty() {
        return Err("DNS resolution returned no addresses".to_string());
    }

    // Reject the whole name if any answer is non-public. Accepting a mixed
    // answer would leave a rebinding window between validation and connect.
    for address in &addresses {
        if is_blocked_ip(address.ip()) {
            return Err(format!("non-public address {}", address.ip()));
        }
    }
    Ok(addresses)
}

fn connect_target(addresses: &[SocketAddr]) -> Result<TcpStream, String> {
    let mut last_error = None;
    for address in addresses {
        match TcpStream::connect_timeout(address, CONNECT_TIMEOUT) {
            Ok(stream) => return Ok(stream),
            Err(error) => last_error = Some(error),
        }
    }
    Err(match last_error {
        Some(error) => error.to_string(),
        None => "no resolved addresses".to_string(),
    })
}

fn tunnel(client: &mut TcpStream, mut target: TcpStream) {
    let client_reader = match client.try_clone() {
        Ok(stream) => stream,
        Err(_) => return,
    };
    let target_writer = match target.try_clone() {
        Ok(stream) => stream,
        Err(_) => return,
    };

    let upload = thread::Builder::new()
        .name("gossamer-ssrf-upload".to_string())
        .spawn(move || {
            let mut client_reader = client_reader;
            let mut target_writer = target_writer;
            let _ = std::io::copy(&mut client_reader, &mut target_writer);
            let _ = target_writer.shutdown(Shutdown::Write);
        });

    let _ = std::io::copy(&mut target, client);
    let _ = client.shutdown(Shutdown::Write);
    if let Ok(upload) = upload {
        let _ = upload.join();
    }
}

fn respond(stream: &mut TcpStream, status: &str, extra_headers: &str) {
    let body = format!("{status}\n");
    let response = format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n{extra_headers}\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

/// Reject anything that is not a globally routable public address.
fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_blocked_ipv4(ip),
        IpAddr::V6(ip) => is_blocked_ipv6(ip),
    }
}

fn is_blocked_ipv4(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_broadcast()
        || octets[0] == 0
        || octets[0] >= 240
        || (octets[0] == 100 && (64..=127).contains(&octets[1]))
        || (octets[0] == 192 && octets[1] == 0 && octets[2] == 0)
        || (octets[0] == 192 && octets[1] == 0 && octets[2] == 2)
        || (octets[0] == 192 && octets[1] == 88 && octets[2] == 99)
        || (octets[0] == 198 && (octets[1] == 18 || octets[1] == 19))
        || (octets[0] == 198 && octets[1] == 51 && octets[2] == 100)
        || (octets[0] == 203 && octets[1] == 0 && octets[2] == 113)
}

fn is_blocked_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(ipv4) = ip.to_ipv4_mapped().or_else(|| ip.to_ipv4()) {
        return is_blocked_ipv4(ipv4);
    }

    let segments = ip.segments();
    ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_multicast()
        || ip.is_unique_local()
        || ip.is_unicast_link_local()
        || (segments[0] & 0xffc0) == 0xfec0 // deprecated site-local
        || (segments[0] == 0x2001
            && (segments[1] == 0x0000 // Teredo
                || segments[1] == 0x0db8 // documentation
                || (segments[1] & 0xfff0) == 0x0010 // ORCHID
                || (segments[1] & 0xfff0) == 0x0020)) // ORCHIDv2
        || segments[0] == 0x2002 // 6to4
        || (segments[0] == 0x0064 && segments[1] == 0xff9b) // NAT64
        || (segments[0] == 0x0100
            && segments[1] == 0
            && segments[2] == 0
            && segments[3] == 0) // discard-only
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(value: &str) -> IpAddr {
        value.parse().expect("test IP")
    }

    #[test]
    fn blocks_private_and_special_ipv4() {
        for value in [
            "0.0.0.0",
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "198.18.0.1",
            "224.0.0.1",
            "255.255.255.255",
            "240.0.0.1",
        ] {
            assert!(is_blocked_ip(ip(value)), "{value} should be blocked");
        }
    }

    #[test]
    fn allows_public_ipv4() {
        for value in ["8.8.8.8", "1.1.1.1", "93.184.216.34"] {
            assert!(!is_blocked_ip(ip(value)), "{value} should be public");
        }
    }

    #[test]
    fn blocks_private_and_special_ipv6() {
        for value in [
            "::",
            "::1",
            "fe80::1",
            "fc00::1",
            "ff02::1",
            "2001:db8::1",
            "2001::1",
            "2001:20::1",
            "2002::1",
            "100::1",
            "64:ff9b::7f00:1",
            "::ffff:127.0.0.1",
        ] {
            assert!(is_blocked_ip(ip(value)), "{value} should be blocked");
        }
    }

    #[test]
    fn allows_public_ipv6() {
        assert!(!is_blocked_ip(ip("2606:4700:4700::1111")));
    }

    #[test]
    fn parses_connect_authorities() {
        assert_eq!(
            parse_authority("example.com:443").unwrap(),
            ("example.com".to_string(), 443)
        );
        assert_eq!(
            parse_authority("[2606:4700:4700::1111]:443").unwrap(),
            ("2606:4700:4700::1111".to_string(), 443)
        );
        assert_eq!(
            parse_authority("2606:4700:4700::1111:443").unwrap(),
            ("2606:4700:4700::1111".to_string(), 443)
        );
        assert!(parse_authority("example.com").is_err());
        assert!(parse_authority("example.com:0").is_err());
        assert!(parse_authority("user@example.com:443").is_err());
    }

    #[test]
    fn restricted_ports() {
        assert!(allowed_port(80));
        assert!(allowed_port(443));
        assert!(!allowed_port(22));
        assert!(!allowed_port(8080));
    }

    #[test]
    fn rejects_loopback_resolution() {
        assert!(resolve_target("127.0.0.1", 80).is_err());
        assert!(resolve_target("::1", 443).is_err());
    }

    #[test]
    fn accepts_public_ip_literal() {
        let addresses = resolve_target("8.8.8.8", 443).expect("public address");
        assert_eq!(addresses, vec![SocketAddr::from(([8, 8, 8, 8], 443))]);
    }

    fn connect_request(proxy: &SsrfProxy, authority: &str, authenticated: bool) -> String {
        let url = url::Url::parse(proxy.url()).expect("proxy URL");
        let host: Ipv4Addr = url.host_str().expect("proxy host").parse().expect("IPv4");
        let port = url.port().expect("proxy port");
        let address = SocketAddr::from((host, port));
        let auth = format!(
            "Basic {}",
            BASE64.encode(format!(
                "{}:{}",
                url.username(),
                url.password().unwrap_or_default()
            ))
        );

        let mut stream = TcpStream::connect(address).expect("proxy connection");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("read timeout");
        let auth_header = if authenticated {
            format!("Proxy-Authorization: {auth}\r\n")
        } else {
            String::new()
        };
        write!(
            stream,
            "CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n{auth_header}\r\n"
        )
        .expect("proxy request");
        let mut response = String::new();
        stream
            .read_to_string(&mut response)
            .expect("proxy response");
        response
    }

    #[test]
    fn proxy_requires_authentication() {
        let proxy = SsrfProxy::start().expect("proxy starts");
        let response = connect_request(&proxy, "8.8.8.8:443", false);
        assert!(response.starts_with("HTTP/1.1 407"), "{response}");
    }

    #[test]
    fn proxy_blocks_private_targets() {
        let proxy = SsrfProxy::start().expect("proxy starts");
        let response = connect_request(&proxy, "127.0.0.1:80", true);
        assert!(response.starts_with("HTTP/1.1 403"), "{response}");
    }

    #[test]
    fn proxy_blocks_disallowed_ports() {
        let proxy = SsrfProxy::start().expect("proxy starts");
        let response = connect_request(&proxy, "8.8.8.8:8080", true);
        assert!(response.starts_with("HTTP/1.1 403"), "{response}");
    }
}
