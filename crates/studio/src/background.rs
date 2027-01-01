//! Long work runs on its own thread, so the window keeps answering.
use iced::futures::channel::oneshot;

/// The error is empty when the work itself has crashed.
pub(crate) async fn run<T: Send + 'static>(
    name: &str,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    let (send, recv) = oneshot::channel();
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            // Nobody listens when the application is closing.
            let _ = send.send(work());
        })
        .map_err(|e| e.to_string())?;
    recv.await.map_err(|_| String::new())
}
