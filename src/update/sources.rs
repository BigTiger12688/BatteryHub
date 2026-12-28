//! Only these fixed origins are trusted for transport. The offline signing
//! keys remain the only trust roots for data, regardless of which host wins.
use super::{REPO, get};
use std::{sync::mpsc, thread, time::Duration};

pub(super) const MIRROR: &str = "update.tiger007.com";
// Clients using the original standalone feed reject newer protocol fields.
pub(super) const LIBRARY_CHANNEL: &str = "device-library/standalone-v2";
pub(super) const RAW: &str = "raw.githubusercontent.com";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Source {
    R2,
    GitHub,
}
impl Source {
    pub(super) fn endpoint(
        self,
        product: &str,
        tag: &str,
        name: &str,
    ) -> (&'static str, String, bool) {
        match self {
            Self::R2 => {
                let tag = tag.to_ascii_lowercase();
                (MIRROR, format!("/{product}/releases/{tag}/{name}"), false)
            }
            Self::GitHub => (
                "github.com",
                format!("/{REPO}/releases/download/{tag}/{name}"),
                true,
            ),
        }
    }

    pub(super) fn index(self, library: bool) -> Result<Option<Vec<u8>>, String> {
        let product = if library {
            LIBRARY_CHANNEL
        } else {
            "software"
        };
        let (host, path) = match self {
            Self::R2 if !library => (MIRROR, "/software/current.json".to_owned()),
            Self::R2 => (MIRROR, format!("/{product}/latest.json")),
            Self::GitHub => {
                let branch = if library {
                    LIBRARY_CHANNEL
                } else {
                    "update-feed/software"
                };
                (RAW, format!("/{REPO}/{branch}/latest.json"))
            }
        };
        get(host, &path, 16 * 1024, false)
    }
}

// Ask both static sites. A slow or blocked origin must not hold up a healthy
// one. Give the other site a short window to supply a newer signed release.
pub(super) fn race<T: Send + 'static>(
    read: impl Fn(Source) -> Result<Option<T>, String> + Copy + Send + 'static,
    choose: impl FnOnce(T, T) -> Result<T, String>,
) -> Result<Option<T>, String> {
    let (tx, rx) = mpsc::channel();
    for source in [Source::R2, Source::GitHub] {
        let tx = tx.clone();
        thread::Builder::new()
            .name("update-index".into())
            .spawn(move || {
                let _ = tx.send(read(source));
            })
            .map_err(super::io_error)?;
    }
    drop(tx);
    let mut found = None;
    for _ in 0..2 {
        let wait = if found.is_some() {
            Duration::from_millis(1250)
        } else {
            Duration::from_secs(20)
        };
        match rx.recv_timeout(wait) {
            Ok(Ok(Some(value))) => {
                if let Some(first) = found {
                    return choose(first, value).map(Some);
                }
                found = Some(value);
            }
            // No usable static index on this host. If both fail the caller
            // will check the original release endpoint. Never mask a conflict.
            Ok(Ok(None) | Err(_)) => {}
            Err(_) => break,
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn either_host_can_fail_and_stale_mirrors_do_not_win() {
        for failed in [Source::GitHub, Source::R2] {
            let result = race(
                move |s| {
                    if s == failed {
                        Err("unavailable".into())
                    } else {
                        Ok(Some(1))
                    }
                },
                |_, _| unreachable!(),
            )
            .unwrap();
            assert_eq!(result, Some(1));
        }
        let result = race(
            |s| Ok(Some(if s == Source::R2 { 1 } else { 2 })),
            |a, b| Ok(a.max(b)),
        )
        .unwrap();
        assert_eq!(result, Some(2));
        assert_eq!(
            race::<u8>(|_| Err("bad".into()), |_, _| unreachable!()).unwrap(),
            None
        );
        assert!(race(|_| Ok(Some(1)), |_, _| Err("conflict".into())).is_err());
    }
}
