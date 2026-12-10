use std::{
    net::IpAddr,
    sync::{Arc, OnceLock},
    time::Duration,
};

use reqwest::{
    Client, Url,
    dns::{Addrs, Name, Resolve, Resolving},
    header::LOCATION,
    redirect::Policy,
};

pub const MAX_IMAGE_BYTES: usize = 6 * 1024 * 1024;

struct PublicIpResolver;

impl Resolve for PublicIpResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let addresses: Vec<_> = tokio::net::lookup_host((host.as_str(), 0)).await?.collect();
            if addresses.is_empty() || addresses.iter().any(|address| !is_public_ip(address.ip())) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "resolved address is not public",
                )
                .into());
            }
            let addrs: Addrs = Box::new(addresses.into_iter());
            Ok(addrs)
        })
    }
}

fn shared_client() -> Option<&'static Client> {
    static CLIENT: OnceLock<Option<Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            Client::builder()
                .redirect(Policy::none())
                .timeout(Duration::from_secs(5))
                .dns_resolver(Arc::new(PublicIpResolver))
                .build()
                .ok()
        })
        .as_ref()
}

pub async fn download(address: &str) -> Option<Vec<u8>> {
    let client = shared_client()?;
    let mut url = Url::parse(address).ok()?;
    let mut response = None;
    for hop in 0..=3 {
        if !safe_url(&url) {
            return None;
        }
        let current = client.get(url.clone()).send().await.ok()?;
        if current.status().is_redirection() {
            if hop == 3 {
                return None;
            }
            let location = current.headers().get(LOCATION)?.to_str().ok()?;
            url = next_redirect_url(current.url(), location, hop)?;
            continue;
        }
        response = Some(current.error_for_status().ok()?);
        break;
    }
    let mut response = response?;
    if response
        .content_length()
        .is_some_and(|length| length > MAX_IMAGE_BYTES as u64)
    {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > MAX_IMAGE_BYTES - bytes.len() {
            return None;
        }
        bytes.extend(chunk);
    }
    Some(bytes)
}

fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            let cgnat = a == 100 && (b & 0xc0) == 64; // 100.64.0.0/10
            let this_network = a == 0; // 0.0.0.0/8
            let benchmarking = a == 198 && (b & 0xfe) == 18; // 198.18.0.0/15
            let documentation = (a == 192 && b == 0 && c == 2) // 192.0.2.0/24
                || (a == 198 && b == 51 && c == 100) // 198.51.100.0/24
                || (a == 203 && b == 0 && c == 113); // 203.0.113.0/24
            let reserved = a >= 240; // 240.0.0.0/4
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_multicast()
                || ip == std::net::Ipv4Addr::BROADCAST
                || cgnat
                || this_network
                || benchmarking
                || documentation
                || reserved)
        }
        IpAddr::V6(ip) => {
            let [s0, s1, ..] = ip.segments();
            let documentation = s0 == 0x2001 && s1 == 0x0db8; // 2001:db8::/32
            !(ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_multicast()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
                || documentation
                || ip
                    .to_ipv4_mapped()
                    .is_some_and(|mapped| !is_public_ip(IpAddr::V4(mapped))))
        }
    }
}

fn next_redirect_url(current: &Url, location: &str, hop: usize) -> Option<Url> {
    if hop >= 3 {
        return None;
    }
    let target = current.join(location).ok()?;
    safe_url(&target).then_some(target)
}

fn safe_url(url: &Url) -> bool {
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host
        .trim_matches(['[', ']'])
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
    {
        return false;
    }
    host.parse::<IpAddr>().map_or(true, is_public_ip)
}

#[cfg(test)]
mod tests {
    use super::{is_public_ip, next_redirect_url, safe_url};
    use reqwest::Url;
    use std::net::IpAddr;

    #[test]
    fn public_ip_rejects_private_cgnat_doc_benchmark_and_mapped() {
        for addr in [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "0.0.0.1",
            "100.64.0.1",
            "100.127.255.254",
            "192.0.2.1",
            "198.51.100.1",
            "203.0.113.1",
            "198.18.0.1",
            "198.19.255.254",
            "240.0.0.1",
            "::1",
            "fc00::1",
            "fe80::1",
            "2001:db8::1",
            "::ffff:100.64.0.1",
            "::ffff:127.0.0.1",
        ] {
            let ip: IpAddr = addr.parse().unwrap();
            assert!(!is_public_ip(ip), "expected non-public: {addr}");
        }

        for addr in ["1.1.1.1", "8.8.8.8", "100.128.0.1", "2606:4700:4700::1111"] {
            let ip: IpAddr = addr.parse().unwrap();
            assert!(is_public_ip(ip), "expected public: {addr}");
        }
    }

    #[test]
    fn redirect_targets_must_be_https_credential_free_and_public() {
        for address in [
            "http://images.example.com/poster.jpg",
            "https://user@images.example.com/poster.jpg",
            "https://127.0.0.1/poster.jpg",
            "https://10.2.3.4/poster.jpg",
            "https://[::1]/poster.jpg",
            "https://printer.local/poster.jpg",
            "https://service.internal/poster.jpg",
        ] {
            assert!(!safe_url(&Url::parse(address).unwrap()), "{address}");
        }
        assert!(safe_url(
            &Url::parse("https://images.example.com/poster.jpg").unwrap()
        ));
    }

    #[test]
    fn redirects_recheck_the_target_and_stop_after_three_hops() {
        let current = Url::parse("https://images.example.com/a.jpg").unwrap();
        assert!(next_redirect_url(&current, "/b.jpg", 0).is_some());
        assert!(next_redirect_url(&current, "http://images.example.com/b.jpg", 0).is_none());
        assert!(next_redirect_url(&current, "https://127.0.0.1/b.jpg", 0).is_none());
        assert!(next_redirect_url(&current, "/b.jpg", 2).is_some());
        assert!(next_redirect_url(&current, "/b.jpg", 3).is_none());
    }
}
