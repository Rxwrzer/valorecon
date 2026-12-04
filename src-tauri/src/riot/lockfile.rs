use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum LockfileError {
    #[error("VALORANT is not running (lockfile not found)")]
    NotFound,
    #[error("Failed to read lockfile: {0}")]
    Io(#[from] std::io::Error),
    #[error("Lockfile format unrecognized")]
    BadFormat,
}

#[derive(Debug, Clone)]
pub struct Lockfile {
    pub pid: u32,
    pub port: u16,
    pub password: String,
    pub protocol: String,
}

impl Lockfile {
    pub fn base_url(&self) -> String {
        format!("{}://127.0.0.1:{}", self.protocol, self.port)
    }
}

pub fn lockfile_path() -> PathBuf {
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    PathBuf::from(local)
        .join("Riot Games")
        .join("Riot Client")
        .join("Config")
        .join("lockfile")
}

pub fn read_lockfile() -> Result<Lockfile, LockfileError> {
    let path = lockfile_path();
    if !path.exists() {
        return Err(LockfileError::NotFound);
    }
    let text = std::fs::read_to_string(path)?;
    let lock = parse_lockfile(&text)?;
    // A Riot Client that crashed leaves its lockfile behind. Polling its dead
    // port then failed with a connection error every few seconds instead of
    // saying the game is not running. Nobody listening = not running.
    if !port_is_listening(lock.port) {
        return Err(LockfileError::NotFound);
    }
    Ok(lock)
}

fn parse_lockfile(text: &str) -> Result<Lockfile, LockfileError> {
    // Format: name:pid:port:password:protocol
    let parts: Vec<&str> = text.trim().splitn(5, ':').collect();
    if parts.len() < 5 {
        return Err(LockfileError::BadFormat);
    }
    Ok(Lockfile {
        pid: parts[1].parse().unwrap_or(0),
        port: parts[2].parse().map_err(|_| LockfileError::BadFormat)?,
        password: parts[3].to_string(),
        protocol: parts[4].to_string(),
    })
}

/// Whether something accepts connections on `127.0.0.1:port`. On localhost a
/// closed port is refused at once, so this costs next to nothing per poll.
fn port_is_listening(port: u16) -> bool {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(300)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_riot_client_lockfile() {
        let l = parse_lockfile("Riot Client:12345:56789:s3cr3t:https\n").unwrap();
        assert_eq!((l.pid, l.port, l.password.as_str(), l.protocol.as_str()), (12345, 56789, "s3cr3t", "https"));
        assert_eq!(l.base_url(), "https://127.0.0.1:56789");
        assert!(matches!(parse_lockfile("garbage"), Err(LockfileError::BadFormat)));
    }

    #[test]
    fn a_dead_port_reads_as_not_listening() {
        // Bind and release a port: nothing listens on it afterwards.
        let port = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        assert!(!port_is_listening(port));

        let live = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        assert!(port_is_listening(live.local_addr().unwrap().port()));
    }
}
