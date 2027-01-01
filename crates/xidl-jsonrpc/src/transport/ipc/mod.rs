#[cfg(any(windows, test))]
mod pipe_name;
#[cfg(test)]
mod tests;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub use unix::{IpcListener, connect_ipc};
#[cfg(windows)]
pub use windows::{IpcListener, connect_ipc};
