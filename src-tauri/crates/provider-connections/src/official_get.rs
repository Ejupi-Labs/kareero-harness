//! One bounded JSON GET to an API endpoint derived by a reviewed source adapter.
use crate::greenhouse::approved_addresses;
use reqwest::Client;
use std::{future::Future, time::Duration};

const MAX_BODY_BYTES: usize = 256 * 1024;

pub(crate) enum ReadError {
    Refused,
    Unavailable,
    InvalidResponse,
    /// The source answered that it has no such record.
    Gone,
}

pub(crate) async fn get(host: &str, api_url: &str) -> Result<Vec<u8>, ReadError> {
    let resolved =
        tokio::time::timeout(Duration::from_secs(5), tokio::net::lookup_host((host, 443)))
            .await
            .map_err(|_| ReadError::Unavailable)?
            .map_err(|_| ReadError::Unavailable)?;
    let addresses = approved_addresses(resolved).ok_or(ReadError::Refused)?;
    let client = Client::builder()
        .tls_backend_native()
        .http1_only()
        .no_proxy()
        .referer(false)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .pool_max_idle_per_host(0)
        .timeout(Duration::from_secs(15))
        .resolve_to_addrs(host, &addresses)
        .build()
        .map_err(|_| ReadError::Unavailable)?;
    get_with(client, api_url, |client, request| async move {
        client.execute(request).await
    })
    .await
}

pub(crate) async fn get_with<F, Fut>(
    client: Client,
    api_url: &str,
    send: F,
) -> Result<Vec<u8>, ReadError>
where
    F: FnOnce(Client, reqwest::Request) -> Fut,
    Fut: Future<Output = Result<reqwest::Response, reqwest::Error>>,
{
    let request = client
        .get(api_url)
        .header(reqwest::header::ACCEPT, "application/json")
        .build()
        .map_err(|_| ReadError::Unavailable)?;
    let mut response = send(client, request)
        .await
        .map_err(|_| ReadError::Unavailable)?;
    if matches!(response.status().as_u16(), 404 | 410) {
        return Err(ReadError::Gone);
    }
    if !response.status().is_success() {
        return Err(ReadError::Unavailable);
    }
    if response
        .content_length()
        .is_some_and(|size| size > MAX_BODY_BYTES as u64)
    {
        return Err(ReadError::InvalidResponse);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| ReadError::Unavailable)? {
        if chunk.len() > MAX_BODY_BYTES - body.len() {
            return Err(ReadError::InvalidResponse);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}
