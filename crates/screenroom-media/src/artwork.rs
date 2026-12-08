use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};

use reqwest::{Client, Url, header::LOCATION, redirect::Policy};

pub const MAX_IMAGE_BYTES: usize = 6 * 1024 * 1024;

pub async fn download(address: &str) -> Option<Vec<u8>> {
    let mut url = Url::parse(address).ok()?;
    let mut response = None;
    for hop in 0..=3 {
        if !safe_url(&url) {
            return None;
        }
        let host = url.host_str()?;
        let port = url.port_or_known_default()?;
        let resolved = resolve_public_host(host, port).await?;
        let mut builder = Client::builder()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(5));
        if let Some(address) = resolved {
            builder = builder.resolve(host, address);
        }
        let client = builder.build().ok()?;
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

async fn resolve_public_host(host: &str, port: u16) -> Option<Option<SocketAddr>> {
    let normalized = host.trim_matches(['[', ']']);
    if let Ok(ip) = normalized.parse::<IpAddr>() {
        return is_public_ip(ip).then_some(None);
    }
    let addresses = tokio::net::lookup_host((normalized, port)).await.ok()?;
    let mut public = None;
    for address in addresses {
        if !is_public_ip(address.ip()) {
            return None;
        }
        public.get_or_insert(address);
    }
    public.map(Some)
}

fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_multicast()
                || ip == std::net::Ipv4Addr::BROADCAST)
        }
        IpAddr::V6(ip) => {
            !(ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_multicast()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
                || ip.to_ipv4_mapped().is_some_and(|mapped| {
                    mapped.is_private()
                        || mapped.is_loopback()
                        || mapped.is_link_local()
                        || mapped.is_unspecified()
                        || mapped.is_multicast()
                }))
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
    use super::{next_redirect_url, safe_url};
    use reqwest::Url;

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
