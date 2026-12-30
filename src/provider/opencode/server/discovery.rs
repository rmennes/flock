//! Finding the running server through the registration file it writes.

use std::ffi::OsString;
use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};

use anyhow::{Context, anyhow};
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct Registration {
    pub url: String,
    pub pid: u32,
    pub password: Option<String>,
    pub version: Option<String>,
}

/// Where OpenCode registers its server, on every platform. Only the release channels use
/// this file name; a locally built OpenCode writes `service-<channel>.json`.
pub(super) fn registration_path(
    xdg_state_home: Option<OsString>,
    home: Option<PathBuf>,
) -> Option<PathBuf> {
    let state_home = xdg_state_home
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| home.map(|home| home.join(".local").join("state")))?;
    Some(state_home.join("opencode").join("service.json"))
}

pub(super) fn read_registration(path: &Path) -> anyhow::Result<Option<Registration>> {
    let text = match std::fs::read(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("reading {}", path.display())),
    };
    // serde's message can quote the offending value, which here may be the password.
    serde_json::from_slice(&text).map(Some).map_err(|error| {
        anyhow!(
            "{} is not a server registration (line {}, column {})",
            path.display(),
            error.line(),
            error.column()
        )
    })
}

/// The address to connect to, refusing any that would send the password off this machine.
/// The URL is never quoted, since it could carry credentials.
pub(super) fn loopback_address(url: &str) -> anyhow::Result<SocketAddr> {
    let authority = url
        .strip_prefix("http://")
        .map(|rest| rest.strip_suffix('/').unwrap_or(rest));
    authority
        .and_then(|authority| match authority.strip_prefix("localhost:") {
            Some(port) => Some(SocketAddr::from((Ipv4Addr::LOCALHOST, port.parse().ok()?))),
            None => authority.parse().ok(),
        })
        .filter(|address| {
            address.ip() == Ipv6Addr::LOCALHOST
                || matches!(address, SocketAddr::V4(v4) if v4.ip().is_loopback())
        })
        .context("refusing an OpenCode server whose address is not plain HTTP on loopback")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_registration_lives_under_the_xdg_state_home() {
        let path = registration_path(Some("/state".into()), Some("/home/someone".into()));

        assert_eq!(path, Some(PathBuf::from("/state/opencode/service.json")));
    }

    #[test]
    fn an_empty_or_relative_state_home_falls_back_to_the_home_directory() {
        for unusable in [None, Some(OsString::new()), Some("relative".into())] {
            let path = registration_path(unusable, Some("/home/someone".into()));

            assert_eq!(
                path,
                Some(PathBuf::from(
                    "/home/someone/.local/state/opencode/service.json"
                ))
            );
        }
    }

    #[test]
    fn loopback_addresses_are_accepted() {
        for url in [
            "http://127.0.0.1:49374",
            "http://127.0.0.1:49374/",
            "http://[::1]:49374",
            "http://localhost:49374",
        ] {
            let address = loopback_address(url).expect(url);

            assert_eq!(address.port(), 49374);
            assert!(address.ip().is_loopback());
        }
    }

    #[test]
    fn any_other_address_is_refused_without_quoting_it() {
        for url in [
            "http://192.168.1.20:49374",
            "http://0.0.0.0:49374",
            "http://example.com:49374",
            "http://localhost.example.com:49374",
            "http://127.0.0.1@example.com:49374",
            "http://user:secret@127.0.0.1:49374",
            "https://127.0.0.1:49374",
            "http://127.0.0.1:49374/elsewhere",
        ] {
            let error = loopback_address(url).expect_err(url);

            assert!(!format!("{error:#}").contains(url), "{error:#}");
        }
    }

    #[test]
    fn a_malformed_registration_is_reported_without_its_contents() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("service.json");
        std::fs::write(&path, r#"{"url":"http://127.0.0.1:1","pid":"hunter2"}"#)
            .expect("registration");

        let Err(error) = read_registration(&path) else {
            panic!("a pid that is not a number was accepted");
        };

        assert!(!format!("{error:#}{error:?}").contains("hunter2"));
    }
}
