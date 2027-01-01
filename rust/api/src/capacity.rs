//! Admit before accepting, so excess connections wait in the OS backlog.
//! The socket itself owns its slot, including idle keep-alives and slow output.
use axum::serve::Listener;
use std::{
    io,
    net::SocketAddr,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::{TcpListener, TcpStream},
    sync::{OwnedSemaphorePermit, Semaphore},
    time::{Instant, Sleep, sleep},
};

pub(super) struct Bounded {
    listener: TcpListener,
    slots: Arc<Semaphore>,
    idle: Duration,
}
impl Bounded {
    pub(super) fn new(listener: TcpListener) -> Self {
        Self {
            listener,
            slots: Arc::new(Semaphore::new(128)),
            idle: Duration::from_secs(180),
        }
    }
}
pub(super) struct Connection {
    socket: TcpStream,
    _permit: OwnedSemaphorePermit,
    timeout: Pin<Box<Sleep>>,
    idle: Duration,
}
impl Listener for Bounded {
    type Io = Connection;
    type Addr = SocketAddr;
    async fn accept(&mut self) -> (Connection, SocketAddr) {
        let permit = self
            .slots
            .clone()
            .acquire_owned()
            .await
            .expect("private semaphore stays open");
        let (socket, addr) = Listener::accept(&mut self.listener).await;
        (
            Connection {
                socket,
                _permit: permit,
                timeout: Box::pin(sleep(self.idle)),
                idle: self.idle,
            },
            addr,
        )
    }
    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }
}
impl Connection {
    fn deadline(&mut self, cx: &mut Context<'_>) -> io::Result<()> {
        if self.timeout.as_mut().poll(cx).is_ready() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(())
    }
    fn progress(&mut self) {
        self.timeout.as_mut().reset(Instant::now() + self.idle);
    }
}
impl AsyncRead for Connection {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        self.deadline(cx)?;
        let before = buf.filled().len();
        let result = Pin::new(&mut self.socket).poll_read(cx, buf);
        if buf.filled().len() > before {
            self.progress()
        }
        result
    }
}
impl AsyncWrite for Connection {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.deadline(cx)?;
        let result = Pin::new(&mut self.socket).poll_write(cx, buf);
        if matches!(result,Poll::Ready(Ok(n)) if n>0) {
            self.progress()
        }
        result
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.deadline(cx)?;
        Pin::new(&mut self.socket).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.socket).poll_shutdown(cx)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        time::timeout,
    };
    async fn lane() -> (Bounded, TcpStream, Connection) {
        let mut l = Bounded::new(TcpListener::bind("127.0.0.1:0").await.unwrap());
        l.slots = Arc::new(Semaphore::new(1));
        l.idle = Duration::from_millis(180);
        let client = TcpStream::connect(l.local_addr().unwrap()).await.unwrap();
        let (socket, _) = l.accept().await;
        (l, client, socket)
    }
    #[tokio::test]
    async fn idle_socket_holds_one_slot_until_drop() {
        let (mut l, mut first, mut socket) = lane().await;
        let mut second = TcpStream::connect(l.local_addr().unwrap()).await.unwrap();
        second.write_all(b"x").await.unwrap();
        assert!(
            timeout(Duration::from_millis(30), l.accept())
                .await
                .is_err()
        );
        first.write_all(b"GET /").await.unwrap();
        let mut header = [0; 5];
        socket.read_exact(&mut header).await.unwrap();
        assert_eq!(&header, b"GET /");
        let err = timeout(Duration::from_secs(3), socket.read_u8())
            .await
            .unwrap()
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        assert_eq!(l.slots.available_permits(), 0);
        drop(socket);
        let (mut next, _) = timeout(Duration::from_secs(2), l.accept()).await.unwrap();
        assert_eq!(next.read_u8().await.unwrap(), b'x');
        drop(next);
        assert_eq!(l.slots.available_permits(), 1);
    }
    #[tokio::test]
    async fn stalled_output_times_out_without_extending_custody() {
        let (l, _client, mut socket) = lane().await;
        let block = vec![42; 65536];
        let err = timeout(Duration::from_secs(8), async {
            for _ in 0..1024 {
                if let Err(e) = socket.write_all(&block).await {
                    return e;
                }
            }
            panic!("loopback unexpectedly accepted 64 MiB without a reader")
        })
        .await
        .unwrap();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        drop(socket);
        assert_eq!(l.slots.available_permits(), 1);
    }
}
