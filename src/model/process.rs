use serde::Serialize;

/// The running process of a session.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct SessionProcess {
    pub pid: u32,
    /// As `ps -o lstart=` prints it in UTC; tells the process apart from a later one that
    /// reuses the PID.
    #[serde(skip_serializing)]
    pub start_time: String,
}
