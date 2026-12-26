// This replacement is compiled only in the disposable HTTP qualification tree.
// A PantaAccess is built as usual. Its ordinary HTTPS client remains unchanged.
// The identical local builder settings are used without the HTTPS-only switch
// solely for the validated, substituted loopback destination below.
static SAVED_CRITERIA_HTTP_RECEIVER: std::sync::OnceLock<std::net::SocketAddrV4> =
    std::sync::OnceLock::new();

impl crate::PantaAccess {
    /// Disposable native test hook. The caller cannot select a destination.
    pub fn bind_saved_criteria_http_receiver() -> std::io::Result<std::net::TcpListener> {
        use std::{
            io,
            net::{Ipv4Addr, SocketAddr, TcpListener},
        };
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let SocketAddr::V4(address) = listener.local_addr()? else {
            return Err(io::Error::other("fixture receiver is not IPv4"));
        };
        if !address.ip().is_loopback() || address.port() == 0 {
            return Err(io::Error::other("fixture receiver is not ephemeral loopback"));
        }
        SAVED_CRITERIA_HTTP_RECEIVER
            .set(address)
            .map_err(|_| io::Error::other("fixture receiver already bound"))?;
        Ok(listener)
    }
}

pub(crate) async fn get(_client: &Client, reviewed: Url) -> Result<Reply, ReadFailure> {
    let mut outgoing = provider_url(&reviewed)?;
    let receiver = SAVED_CRITERIA_HTTP_RECEIVER
        .get()
        .ok_or(ReadFailure::TransportUnavailable)?;
    outgoing
        .set_scheme("http")
        .map_err(|_| ReadFailure::InvalidRequest)?;
    outgoing
        .set_host(Some(&receiver.ip().to_string()))
        .map_err(|_| ReadFailure::InvalidRequest)?;
    outgoing
        .set_port(Some(receiver.port()))
        .map_err(|_| ReadFailure::InvalidRequest)?;
    let local_client = builder()
        .build()
        .map_err(|_| ReadFailure::TransportUnavailable)?;
    get_with_deadline(&local_client, outgoing, DEADLINE).await
}
