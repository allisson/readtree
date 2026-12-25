//! Downloads the images that a document shows from other sites, after the person asks (docs/spec.md,
//! section 4.3). Nothing else in Readtree uses the network.

use crate::Error;
use crate::image::{self, Image};
use crate::path::web_address;
use std::future::poll_fn;
use std::sync::{Arc, LazyLock, Mutex};
use std::task::{Poll, Waker};
use std::thread;
use std::time::Duration;
use ureq::Agent;
use ureq::http::Uri;
use ureq::tls::{RootCerts, TlsConfig};

/// From the first look for the site to the last byte.
const MAX_TIME: Duration = Duration::from_secs(30);

/// The address of an image in another site. Having one makes no request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteImage(Uri);

impl RemoteImage {
    /// `None` when `address` is not a complete `https` one, and so never loads.
    pub fn parse(address: &str) -> Option<Self> {
        let uri: Uri = web_address(address)?.parse().ok()?;
        let site = uri.authority()?.as_str();
        // `https://known.com@other.com` goes to the second one.
        let clear = !site.contains('@') && uri.host().is_some_and(|host| !host.is_empty());
        (uri.scheme_str() == Some("https") && clear).then_some(Self(uri))
    }

    /// The name of the site, to show on the screen.
    pub fn site(&self) -> &str {
        self.0.host().unwrap_or_default()
    }

    /// Downloads it, on another thread. Nothing is written to the disk.
    pub async fn load(self) -> Result<Image, Error> {
        static AGENT: LazyLock<Agent> =
            LazyLock::new(|| agent(RootCerts::PlatformVerifier, MAX_TIME));
        type Answer = (Option<Result<Image, Error>>, Option<Waker>);
        let answer = Arc::new(Mutex::new(Answer::default()));
        let give = answer.clone();
        thread::spawn(move || {
            let image = download(&AGENT, self.0);
            let mut answer = give.lock().unwrap();
            answer.0 = Some(image);
            if let Some(waker) = answer.1.take() {
                waker.wake();
            }
        });
        poll_fn(|cx| {
            let mut answer = answer.lock().unwrap();
            match answer.0.take() {
                Some(image) => Poll::Ready(image),
                None => {
                    answer.1 = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        })
        .await
    }
}

/// It has no cookies, and says only that it is Readtree.
fn agent(trusted: RootCerts, time: Duration) -> Agent {
    Agent::config_builder()
        // Also for the address of a redirect.
        .https_only(true)
        .max_redirects(5)
        .timeout_global(Some(time))
        // No connection stays open after its image.
        .max_idle_connections(0)
        .user_agent("Readtree")
        .accept("image/*")
        .tls_config(TlsConfig::builder().root_certs(trusted).build())
        .build()
        .new_agent()
}

fn download(agent: &Agent, address: Uri) -> Result<Image, Error> {
    let answer = agent.get(address).call();
    let answer = answer.map_err(|e| Error::Other(e.to_string()))?;
    image::read(answer.into_body().into_reader())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ImageKind;
    use rustls::crypto::aws_lc_rs;
    use rustls::pki_types::pem::PemObject as _;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer};
    use rustls::{ServerConfig, ServerConnection, StreamOwned};
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;
    use std::time::Instant;
    use ureq::tls::Certificate;

    /// Only for this server. It is for `localhost`, and nothing else trusts it.
    const PEM: &[u8] = include_bytes!("../tests/common/localhost.pem");
    const GIF: &[u8] = b"GIF89a\x01\0\x01\0\0\0\0\x2C\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0\x3B";

    /// Returns its port, and what each request said.
    fn serve() -> (u16, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let requests = Arc::new(Mutex::new(vec![]));
        let seen = requests.clone();
        let certificate = CertificateDer::from_pem_slice(PEM).unwrap();
        let key = PrivateKeyDer::from_pem_slice(PEM).unwrap();
        let config = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![certificate], key)
            .unwrap();
        let config = Arc::new(config);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let (config, seen) = (config.clone(), seen.clone());
                thread::spawn(move || {
                    let connection = ServerConnection::new(config).unwrap();
                    let mut stream = StreamOwned::new(connection, stream.unwrap());
                    let mut request = vec![];
                    while !request.ends_with(b"\r\n\r\n") {
                        let mut byte = [0];
                        // It ends here when the other side does not trust the certificate.
                        if !matches!(stream.read(&mut byte), Ok(1)) {
                            return;
                        }
                        request.push(byte[0]);
                    }
                    let request = String::from_utf8(request).unwrap().to_lowercase();
                    let path = request.split(' ').nth(1).unwrap().to_string();
                    seen.lock().unwrap().push(request);
                    let go_to = |place: &str| {
                        format!(
                            "HTTP/1.1 302 Found\r\nLocation: {place}\r\nSet-Cookie: a=b\r\nContent-Length: 0\r\n\r\n"
                        )
                    };
                    let ok = "HTTP/1.1 200 OK\r\nSet-Cookie: a=b\r\nConnection: close\r\n\r\n";
                    let _ = match path.as_str() {
                        "/image" => stream.write_all(&[ok.as_bytes(), GIF].concat()),
                        "/other" => stream.write_all(go_to("/image").as_bytes()),
                        "/http" => stream
                            .write_all(go_to(&format!("http://localhost:{port}/image")).as_bytes()),
                        "/file" => stream.write_all(go_to("file:///etc/hosts").as_bytes()),
                        "/forever" => stream.write_all(go_to("/forever").as_bytes()),
                        "/page" => stream.write_all(format!("{ok}<html></html>").as_bytes()),
                        "/endless" => {
                            let _ = stream.write_all(ok.as_bytes());
                            while stream.write_all(&[b'a'; 64 * 1024]).is_ok() {}
                            Ok(())
                        }
                        "/slow" => {
                            let _ = stream.write_all(ok.as_bytes());
                            // Each byte comes in time, but not all of them.
                            while stream.write_all(b"a").is_ok() && stream.flush().is_ok() {
                                thread::sleep(Duration::from_millis(50));
                            }
                            Ok(())
                        }
                        _ => stream.write_all(b"HTTP/1.1 404 No\r\nContent-Length: 0\r\n\r\n"),
                    };
                    stream.conn.send_close_notify();
                    let _ = stream.flush();
                });
            }
        });
        (port, requests)
    }

    #[test]
    fn downloads_only_images_and_within_the_limits() {
        let (port, requests) = serve();
        let trusted = || RootCerts::from(vec![Certificate::from_pem(PEM).unwrap()]);
        let normal = agent(trusted(), MAX_TIME);
        let get = |agent: &Agent, path: &str| {
            let address = RemoteImage::parse(&format!("https://localhost:{port}{path}")).unwrap();
            download(agent, address.0)
        };
        for path in ["/image", "/other"] {
            let image = get(&normal, path).unwrap();
            assert_eq!((image.kind, image.bytes.as_slice()), (ImageKind::Gif, GIF));
        }
        // The first one, and the redirect with its target.
        let seen = std::mem::take(&mut *requests.lock().unwrap());
        assert_eq!(seen.len(), 3);
        for request in seen {
            let mut names: Vec<_> = request
                .lines()
                .skip(1)
                .filter_map(|line| line.split_once(':'))
                .map(|(name, _)| name.to_string())
                .collect();
            names.sort();
            assert_eq!(names, ["accept", "host", "user-agent"], "{request}");
        }

        for (path, why) in [
            ("/http", "https only"),
            ("/file", ""),
            ("/forever", "redirects"),
        ] {
            let Err(Error::Other(message)) = get(&normal, path) else {
                panic!("{path} loaded");
            };
            assert!(message.contains(why), "{path}: {message}");
        }
        assert_eq!(get(&normal, "/page"), Err(Error::Binary));
        assert!(matches!(get(&normal, "/none"), Err(Error::Other(_))));
        assert!(matches!(get(&normal, "/endless"), Err(Error::TooLarge(_))));

        let start = Instant::now();
        assert!(get(&agent(trusted(), Duration::from_millis(500)), "/slow").is_err());
        assert!(start.elapsed() < Duration::from_secs(5));

        // The system does not know this certificate.
        requests.lock().unwrap().clear();
        assert!(get(&agent(RootCerts::PlatformVerifier, MAX_TIME), "/image").is_err());
        assert!(requests.lock().unwrap().is_empty());
    }

    #[test]
    fn only_complete_https_addresses_are_remote_images() {
        let site = |address| RemoteImage::parse(address).map(|i| i.site().to_string());
        assert_eq!(
            site("HTTPS://Example.com:8443/a b.png?x#y").unwrap(),
            "Example.com"
        );
        assert_eq!(site("https://[::1]/a.png").unwrap(), "[::1]");
        for address in [
            "http://example.com/a.png",
            "//example.com/a.png",
            "images/a.png",
            "https:a.png",
            "https:///a.png",
            "https://:80/a.png",
            "https://known.com@example.com/a.png",
            "https://known.com\\@example.com/a.png",
            "https://ex\u{e1}mple.com/a.png",
            "file:///a.png",
            "data:image/gif;base64,R0lGODlh",
            "",
        ] {
            assert_eq!(site(address), None, "{address}");
        }
    }
}
