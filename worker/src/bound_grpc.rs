#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundConnector {
    pub bind_interface: Option<String>,
    pub bind_address: Option<std::net::IpAddr>,
    pub connect_timeout: std::time::Duration,
    pub keepalive: std::time::Duration,
}

impl tower::Service<tonic::transport::Uri> for BoundConnector {
    type Response = hyper_util::rt::TokioIo<tokio::net::TcpStream>;
    type Error = std::io::Error;
    type Future = std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Self::Response, Self::Error>> + Send>,
    >;

    fn poll_ready(
        &mut self,
        _cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<(), Self::Error>> {
        std::task::Poll::Ready(Ok(()))
    }

    fn call(&mut self, uri: tonic::transport::Uri) -> Self::Future {
        assert!(
            self.bind_interface.is_some() || self.bind_address.is_some(),
            "a connector without a binding would use the default route"
        );
        let connector = self.clone();
        Box::pin(async move {
            let targets = connector.resolve(&uri).await?;
            connector.connect_any(&targets).await.map(hyper_util::rt::TokioIo::new)
        })
    }
}

impl BoundConnector {
    async fn resolve(
        &self,
        uri: &tonic::transport::Uri,
    ) -> Result<Vec<std::net::SocketAddr>, std::io::Error> {
        if uri.scheme_str() != Some("http") {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "bound gRPC connector requires an http:// URI",
            ));
        }
        let host = uri.host().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "missing host in gRPC URI")
        })?;
        let host = host.trim_start_matches('[').trim_end_matches(']');
        let port = uri.port_u16().unwrap_or(80);
        let targets: Vec<std::net::SocketAddr> = tokio::net::lookup_host((host, port))
            .await?
            .filter(|target| {
                self.bind_address.is_none_or(|local_ip| local_ip.is_ipv4() == target.is_ipv4())
            })
            .collect();
        if targets.is_empty() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AddrNotAvailable,
                "no resolved remote address matches the configured --bind-address family",
            ));
        }
        Ok(targets)
    }

    async fn connect_any(
        &self,
        targets: &[std::net::SocketAddr],
    ) -> Result<tokio::net::TcpStream, std::io::Error> {
        let target_count = u32::try_from(targets.len()).unwrap_or(u32::MAX).max(1);
        let target_timeout = self.connect_timeout / target_count;
        let mut last_error = std::io::Error::new(
            std::io::ErrorKind::AddrNotAvailable,
            "no remote address for the bound gRPC socket",
        );
        for &target in targets {
            match tokio::time::timeout(target_timeout, self.connect(target)).await {
                Ok(Ok(stream)) => return Ok(stream),
                Ok(Err(error)) => last_error = error,
                Err(elapsed) => last_error = elapsed.into(),
            }
        }
        Err(last_error)
    }

    async fn connect(
        &self,
        target: std::net::SocketAddr,
    ) -> Result<tokio::net::TcpStream, std::io::Error> {
        let socket = match target {
            std::net::SocketAddr::V4(_) => tokio::net::TcpSocket::new_v4()?,
            std::net::SocketAddr::V6(_) => tokio::net::TcpSocket::new_v6()?,
        };
        if let Some(interface) = &self.bind_interface {
            bind_socket_to_interface(&socket, interface, target.is_ipv6()).await?;
        }
        if let Some(local_ip) = self.bind_address {
            socket.bind(std::net::SocketAddr::new(local_ip, 0))?;
        }
        let keepalive = socket2::TcpKeepalive::new().with_time(self.keepalive);
        socket2::SockRef::from(&socket).set_tcp_keepalive(&keepalive)?;
        socket.set_nodelay(true)?;
        socket.connect(target).await
    }
}

#[cfg(target_os = "linux")]
#[expect(clippy::unused_async, reason = "macOS looks the interface up without blocking")]
async fn bind_socket_to_interface(
    socket: &tokio::net::TcpSocket,
    interface: &str,
    _is_ipv6: bool,
) -> Result<(), std::io::Error> {
    socket.bind_device(Some(interface.as_bytes()))
}

#[cfg(target_os = "macos")]
async fn resolve_interface_index(interface: &str) -> Result<std::num::NonZeroU32, std::io::Error> {
    let scoped = format!("fe80::1%{interface}");
    let addrs = tokio::net::lookup_host((scoped.as_str(), 0_u16)).await?;
    for addr in addrs {
        if let std::net::SocketAddr::V6(v6) = addr
            && let Some(index) = std::num::NonZeroU32::new(v6.scope_id())
        {
            return Ok(index);
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::NotFound,
        format!("network interface `{interface}` not found"),
    ))
}

#[cfg(target_os = "macos")]
async fn bind_socket_to_interface(
    socket: &tokio::net::TcpSocket,
    interface: &str,
    is_ipv6: bool,
) -> Result<(), std::io::Error> {
    let index = resolve_interface_index(interface).await?;
    let sock_ref = socket2::SockRef::from(socket);
    if is_ipv6 {
        sock_ref.bind_device_by_index_v6(Some(index))
    } else {
        sock_ref.bind_device_by_index_v4(Some(index))
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
#[expect(clippy::unused_async, reason = "macOS looks the interface up without blocking")]
async fn bind_socket_to_interface(
    _socket: &tokio::net::TcpSocket,
    _interface: &str,
    _is_ipv6: bool,
) -> Result<(), std::io::Error> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "--bind-interface is only supported on Linux and macOS",
    ))
}

#[cfg(test)]
mod tests {
    use tower::Service as _;

    fn connector(
        bind_interface: Option<String>,
        bind_address: Option<std::net::IpAddr>,
    ) -> crate::bound_grpc::BoundConnector {
        crate::bound_grpc::BoundConnector {
            bind_interface,
            bind_address,
            connect_timeout: std::time::Duration::from_secs(10),
            keepalive: std::time::Duration::from_secs(30),
        }
    }

    async fn spawn_tcp_accept_counter(
        bind_addr: std::net::SocketAddr,
    ) -> (
        std::net::SocketAddr,
        std::sync::Arc<std::sync::atomic::AtomicUsize>,
        tokio::sync::mpsc::UnboundedReceiver<std::net::SocketAddr>,
        tokio::task::JoinHandle<()>,
    ) {
        let listener = tokio::net::TcpListener::bind(bind_addr).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count_task = std::sync::Arc::clone(&count);
        let (peer_tx, peer_rx) = tokio::sync::mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            while let Ok((stream, peer)) = listener.accept().await {
                count_task.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let _ = peer_tx.send(peer);
                drop(stream);
            }
        });
        (addr, count, peer_rx, task)
    }

    #[tokio::test]
    async fn binds_local_ip_on_initial_connect_and_reconnect() {
        let (addr, count, mut peers, task) =
            spawn_tcp_accept_counter(std::net::SocketAddr::from(([127, 0, 0, 1], 0))).await;
        let uri: tonic::transport::Uri = format!("http://{addr}").parse().unwrap();
        let mut connector =
            connector(None, Some(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)));

        let first = connector.call(uri.clone()).await.unwrap();
        drop(first);
        let first_peer = peers.recv().await.unwrap();
        assert_eq!(first_peer.ip(), std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));

        let second = connector.call(uri).await.unwrap();
        drop(second);
        let second_peer = peers.recv().await.unwrap();
        assert_eq!(second_peer.ip(), std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));
        assert_eq!(count.load(std::sync::atomic::Ordering::SeqCst), 2);
        task.abort();
    }

    #[tokio::test]
    async fn rejects_address_family_mismatch_without_fallback() {
        let (addr, count, _peers, task) =
            spawn_tcp_accept_counter(std::net::SocketAddr::from(([127, 0, 0, 1], 0))).await;
        let uri: tonic::transport::Uri = format!("http://{addr}").parse().unwrap();
        let mut connector =
            connector(None, Some(std::net::IpAddr::V6(std::net::Ipv6Addr::LOCALHOST)));
        let error = connector.call(uri).await.unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::AddrNotAvailable);
        assert_eq!(count.load(std::sync::atomic::Ordering::SeqCst), 0);
        task.abort();
    }

    #[tokio::test]
    async fn rejects_nonexistent_interface_without_fallback() {
        let (addr, count, _peers, task) =
            spawn_tcp_accept_counter(std::net::SocketAddr::from(([127, 0, 0, 1], 0))).await;
        let uri: tonic::transport::Uri = format!("http://{addr}").parse().unwrap();
        let mut connector = connector(Some("no_such_iface0".to_owned()), None);
        let error = connector.call(uri).await.unwrap_err();
        assert_ne!(error.kind(), std::io::ErrorKind::Other);
        assert_eq!(count.load(std::sync::atomic::Ordering::SeqCst), 0);
        task.abort();
    }

    #[tokio::test]
    async fn rejects_unassigned_local_address_without_fallback() {
        let (addr, count, _peers, task) =
            spawn_tcp_accept_counter(std::net::SocketAddr::from(([127, 0, 0, 1], 0))).await;
        let uri: tonic::transport::Uri = format!("http://{addr}").parse().unwrap();
        let mut connector =
            connector(None, Some(std::net::IpAddr::V4(std::net::Ipv4Addr::new(192, 0, 2, 1))));
        let error = connector.call(uri).await.unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::AddrNotAvailable);
        assert_eq!(count.load(std::sync::atomic::Ordering::SeqCst), 0);
        task.abort();
    }

    #[tokio::test]
    async fn an_address_that_never_answers_leaves_time_for_the_next_one() {
        let full = tokio::net::TcpSocket::new_v4().unwrap();
        full.bind(std::net::SocketAddr::from(([127, 0, 0, 1], 0))).unwrap();
        let full = full.listen(1).unwrap();
        let full_addr = full.local_addr().unwrap();
        let mut queued = Vec::new();
        let mut hangs = false;
        for _ in 0..16 {
            let connect = tokio::net::TcpStream::connect(full_addr);
            let connected =
                tokio::time::timeout(std::time::Duration::from_millis(500), connect).await;
            hangs = connected.is_err();
            let Ok(stream) = connected else { break };
            queued.push(stream.unwrap());
        }
        assert!(hangs, "the listener still accepts connections");

        let live = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let live_addr = live.local_addr().unwrap();
        let localhost = std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);
        let bound = crate::bound_grpc::BoundConnector {
            connect_timeout: std::time::Duration::from_secs(2),
            ..connector(None, Some(localhost))
        };
        let started = tokio::time::Instant::now();
        let stream = bound.connect_any(&[full_addr, live_addr]).await.unwrap();
        assert!(started.elapsed() < bound.connect_timeout, "{:?}", started.elapsed());
        assert_eq!(stream.peer_addr().unwrap(), live_addr);
        assert_eq!(stream.local_addr().unwrap().ip(), localhost);
        let error = bound.connect_any(&[full_addr]).await.unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
        drop(queued);
    }

    #[tokio::test]
    async fn a_socket_that_cannot_be_bound_does_not_stop_the_next_address() {
        let live = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let live_addr = live.local_addr().unwrap();
        let other_family = std::net::SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, 9));
        let bound = connector(None, Some(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)));
        assert!(bound.connect_any(&[other_family]).await.is_err());
        let stream = bound.connect_any(&[other_family, live_addr]).await.unwrap();
        assert_eq!(stream.peer_addr().unwrap(), live_addr);
    }
}
