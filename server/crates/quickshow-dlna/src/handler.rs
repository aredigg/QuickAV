//! The DLNA HTTP endpoints under `/dlna/`: descriptions, SOAP control, eventing and media.

use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, Read};
use std::sync::Arc;

use quickshow_http::{Body, Method, Request, Response, Status, range};
use quickshow_library::{Access, ItemId, Library};

use crate::cds::{self, BrowseError};
use crate::description::{
    CONNECTION_MANAGER_SCPD, CONTENT_DIRECTORY_SCPD, SOURCE_PROTOCOL_INFO, device, soap_fault,
    soap_response,
};
use crate::didl::DLNA_FEATURES;
use crate::gena::{self, Service, Subscriptions, parse_callback, parse_timeout, property_set};
use crate::xml::parse_soap;

/// The XML content type UPnP control points expect.
const XML: &str = "text/xml; charset=\"utf-8\"";

/// Identity of the DLNA device.
#[derive(Clone, Debug)]
pub struct DlnaConfig {
    /// The friendly name.
    pub name: String,
    /// The device UUID (without `uuid:`).
    pub udn: String,
    /// The server version.
    pub version: String,
}

/// Formats 32 hex digits as a UUID (`8-4-4-4-12`); other input is returned unchanged.
#[must_use]
pub fn uuid_from_hex(hex: &str) -> String {
    if hex.len() != 32 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return hex.to_owned();
    }
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// Creates a random subscription ID (`uuid:…`).
fn random_sid() -> io::Result<String> {
    let mut bytes = [0_u8; 16];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    let hex = bytes
        .iter()
        .fold(String::with_capacity(32), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        });
    Ok(format!("uuid:{}", uuid_from_hex(&hex)))
}

/// The DLNA MediaServer.
pub struct Dlna {
    /// The library (always browsed with restricted access).
    library: Arc<Library>,
    /// Identity.
    config: DlnaConfig,
    /// GENA subscriptions.
    subscriptions: Arc<Subscriptions>,
}

impl Dlna {
    /// Creates the DLNA endpoints over a library.
    #[must_use]
    pub fn new(library: Arc<Library>, config: DlnaConfig) -> Self {
        Self {
            library,
            config,
            subscriptions: Arc::new(Subscriptions::default()),
        }
    }

    /// Returns whether a path belongs to DLNA.
    #[must_use]
    pub fn handles(path: &str) -> bool {
        path.starts_with("/dlna/")
    }

    /// Handles one DLNA request.
    pub async fn handle(&self, request: Request) -> Response {
        let get = matches!(request.method, Method::Get | Method::Head);
        let path = request.path.trim_start_matches("/dlna/").to_owned();
        match (&request.method, path.as_str()) {
            (_, "description.xml") if get => Response::new(Status::OK).bytes(
                XML,
                device(&self.config.name, &self.config.udn, &self.config.version).into_bytes(),
            ),
            (_, "cds.xml") if get => {
                Response::new(Status::OK).bytes(XML, CONTENT_DIRECTORY_SCPD.as_bytes().to_vec())
            }
            (_, "cms.xml") if get => {
                Response::new(Status::OK).bytes(XML, CONNECTION_MANAGER_SCPD.as_bytes().to_vec())
            }
            (Method::Post, "cds/control") => self.content_directory(&request).await,
            (Method::Post, "cms/control") => connection_manager(&request),
            (Method::Subscribe, "cds/event") => {
                self.subscribe(&request, Service::ContentDirectory).await
            }
            (Method::Subscribe, "cms/event") => {
                self.subscribe(&request, Service::ConnectionManager).await
            }
            (Method::Unsubscribe, "cds/event" | "cms/event") => match request.headers.get("sid") {
                Some(sid) if self.subscriptions.unsubscribe(sid) => Response::new(Status::OK),
                _ => Response::new(Status::PRECONDITION_FAILED),
            },
            (_, media) if get && media.starts_with("media/") => {
                match media["media/".len()..].parse::<i64>() {
                    Ok(id) => self.media(&request, ItemId(id)).await,
                    Err(_) => Response::error(Status::NOT_FOUND),
                }
            }
            _ => Response::error(Status::NOT_FOUND),
        }
    }

    /// ContentDirectory actions.
    async fn content_directory(&self, request: &Request) -> Response {
        let Some(call) = parse_soap(&String::from_utf8_lossy(&request.body)) else {
            return fault(401, "Invalid action");
        };
        let service = "ContentDirectory";
        match call.action.as_str() {
            "Browse" => {
                let number = |name: &str| call.argument(name).unwrap_or("0").trim().parse::<u32>();
                let (Ok(start), Ok(count)) = (number("StartingIndex"), number("RequestedCount"))
                else {
                    return fault(402, "Invalid args");
                };
                let id = call.argument("ObjectID").unwrap_or("0").to_owned();
                let flag = call.argument("BrowseFlag").unwrap_or("").to_owned();
                let base = format!("http://{}", request.local);
                let library = Arc::clone(&self.library);
                let result = tokio::task::spawn_blocking(move || {
                    let update_id = library.update_id().unwrap_or(0);
                    cds::browse(&library, &id, &flag, start, count, &base)
                        .map(|result| (result, update_id))
                })
                .await;
                match result {
                    Ok(Ok((result, update_id))) => soap(soap_response(
                        service,
                        "Browse",
                        &[
                            ("Result", &result.result),
                            ("NumberReturned", &result.returned.to_string()),
                            ("TotalMatches", &result.total.to_string()),
                            ("UpdateID", &update_id.to_string()),
                        ],
                    )),
                    Ok(Err(error)) => {
                        let (code, description) = error.code();
                        fault(code, &description)
                    }
                    Err(_) => {
                        let (code, description) =
                            BrowseError::CannotProcess("task failed".into()).code();
                        fault(code, &description)
                    }
                }
            }
            "GetSearchCapabilities" => soap(soap_response(
                service,
                "GetSearchCapabilities",
                &[("SearchCaps", "")],
            )),
            "GetSortCapabilities" => soap(soap_response(
                service,
                "GetSortCapabilities",
                &[("SortCaps", "dc:title")],
            )),
            "GetSystemUpdateID" => {
                let library = Arc::clone(&self.library);
                let id = tokio::task::spawn_blocking(move || library.update_id().unwrap_or(0))
                    .await
                    .unwrap_or(0);
                soap(soap_response(
                    service,
                    "GetSystemUpdateID",
                    &[("Id", &id.to_string())],
                ))
            }
            _ => fault(401, "Invalid action"),
        }
    }

    /// GENA `SUBSCRIBE`: a new subscription (with `CALLBACK` and `NT`) or a renewal (with
    /// `SID`). New subscribers get an initial event right after the response.
    async fn subscribe(&self, request: &Request, service: Service) -> Response {
        let headers = &request.headers;
        let timeout = parse_timeout(headers.get("timeout"));
        let granted = match (
            headers.get("sid"),
            headers.get("callback"),
            headers.get("nt"),
        ) {
            (Some(sid), None, None) => match self.subscriptions.renew(sid, timeout) {
                Some(granted) => granted,
                None => return Response::new(Status::PRECONDITION_FAILED),
            },
            (None, Some(callback), Some(nt)) if nt.trim() == "upnp:event" => {
                let Some(callback) = parse_callback(callback, request.peer.ip()) else {
                    return Response::new(Status::PRECONDITION_FAILED);
                };
                let Ok(sid) = random_sid() else {
                    return Response::error(Status::INTERNAL_ERROR);
                };
                let granted = self
                    .subscriptions
                    .subscribe(sid, service, callback, timeout);
                self.send_initial_event(&granted.sid, service).await;
                granted
            }
            (Some(_), _, _) => return Response::error(Status::BAD_REQUEST),
            _ => return Response::new(Status::PRECONDITION_FAILED),
        };
        Response::new(Status::OK)
            .header("SID", granted.sid)
            .header("TIMEOUT", format!("Second-{}", granted.timeout))
    }

    /// Schedules the initial event (sequence 0) of a new subscription, shortly after the
    /// SUBSCRIBE response has gone out.
    async fn send_initial_event(&self, sid: &str, service: Service) {
        let Some((callback, sequence)) = self.subscriptions.initial_event(sid) else {
            return;
        };
        let body = match service {
            Service::ContentDirectory => {
                let library = Arc::clone(&self.library);
                let id = tokio::task::spawn_blocking(move || library.update_id().unwrap_or(0))
                    .await
                    .unwrap_or(0);
                property_set(&[
                    ("SystemUpdateID", id.to_string()),
                    ("ContainerUpdateIDs", String::new()),
                ])
            }
            Service::ConnectionManager => property_set(&[
                ("SourceProtocolInfo", SOURCE_PROTOCOL_INFO.to_owned()),
                ("SinkProtocolInfo", String::new()),
                ("CurrentConnectionIDs", "0".to_owned()),
            ]),
        };
        let sid = sid.to_owned();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            let _ = gena::notify(&callback, &sid, sequence, &body).await;
        });
    }

    /// Tells ContentDirectory subscribers that the library changed. Deliveries run
    /// concurrently, each with its own timeout, so one slow subscriber delays nobody.
    pub fn library_changed(&self, update_id: u64) {
        let body = Arc::new(property_set(&[
            ("SystemUpdateID", update_id.to_string()),
            ("ContainerUpdateIDs", String::new()),
        ]));
        for (callback, sid, sequence) in self.subscriptions.next_events(Service::ContentDirectory) {
            let body = Arc::clone(&body);
            tokio::spawn(async move {
                let _ = gena::notify(&callback, &sid, sequence, &body).await;
            });
        }
    }

    /// `GET /dlna/media/{id}`: the original file with DLNA streaming headers.
    async fn media(&self, request: &Request, id: ItemId) -> Response {
        let library = Arc::clone(&self.library);
        let item = tokio::task::spawn_blocking(move || library.item(id, Access::Restricted)).await;
        let Ok(Ok(Some(item))) = item else {
            return Response::error(Status::NOT_FOUND);
        };
        let Ok(file) = File::open(&item.path) else {
            return Response::error(Status::NOT_FOUND);
        };
        let Ok(size) = file.metadata().map(|metadata| metadata.len()) else {
            return Response::error(Status::NOT_FOUND);
        };
        let mime = if item.info.has_video() {
            "video/mp4"
        } else {
            "audio/mp4"
        };
        let mut response = match range::evaluate(request.headers.get("range"), size) {
            range::RangeOutcome::Full => {
                let mut response = Response::new(Status::OK);
                response.body = Body::File {
                    file,
                    offset: 0,
                    length: size,
                };
                response
            }
            range::RangeOutcome::Partial { start, end } => {
                let mut response = Response::new(Status::PARTIAL_CONTENT)
                    .header("Content-Range", format!("bytes {start}-{end}/{size}"));
                response.body = Body::File {
                    file,
                    offset: start,
                    length: end - start + 1,
                };
                response
            }
            range::RangeOutcome::Unsatisfiable => {
                return Response::new(Status::RANGE_NOT_SATISFIABLE)
                    .header("Content-Range", format!("bytes */{size}"));
            }
        };
        response.headers.set("Content-Type", mime);
        response.headers.set("Accept-Ranges", "bytes");
        response.headers.set("transferMode.dlna.org", "Streaming");
        response
            .headers
            .set("contentFeatures.dlna.org", DLNA_FEATURES);
        response
    }
}

/// ConnectionManager actions (no connections are tracked: there is one implicit
/// connection 0, as ApusDLNA did).
fn connection_manager(request: &Request) -> Response {
    let Some(call) = parse_soap(&String::from_utf8_lossy(&request.body)) else {
        return fault(401, "Invalid action");
    };
    let service = "ConnectionManager";
    match call.action.as_str() {
        "GetProtocolInfo" => soap(soap_response(
            service,
            "GetProtocolInfo",
            &[("Source", SOURCE_PROTOCOL_INFO), ("Sink", "")],
        )),
        "GetCurrentConnectionIDs" => soap(soap_response(
            service,
            "GetCurrentConnectionIDs",
            &[("ConnectionIDs", "0")],
        )),
        "GetCurrentConnectionInfo" => {
            if call.argument("ConnectionID").map(str::trim) != Some("0") {
                return fault(706, "Invalid connection reference");
            }
            soap(soap_response(
                service,
                "GetCurrentConnectionInfo",
                &[
                    ("RcsID", "-1"),
                    ("AVTransportID", "-1"),
                    ("ProtocolInfo", ""),
                    ("PeerConnectionManager", ""),
                    ("PeerConnectionID", "-1"),
                    ("Direction", "Output"),
                    ("Status", "OK"),
                ],
            ))
        }
        _ => fault(401, "Invalid action"),
    }
}

/// A 200 SOAP response.
fn soap(body: String) -> Response {
    Response::new(Status::OK)
        .bytes(XML, body.into_bytes())
        .header("EXT", "")
}

/// A 500 SOAP fault response.
fn fault(code: u16, description: &str) -> Response {
    Response::new(Status::INTERNAL_ERROR).bytes(XML, soap_fault(code, description).into_bytes())
}

/// Unit tests for helpers.
#[cfg(test)]
mod tests {
    use super::uuid_from_hex;

    /// Hex IDs become UUIDs; anything else is left alone.
    #[test]
    fn uuids() {
        assert_eq!(
            uuid_from_hex("0123456789abcdef0123456789abcdef"),
            "01234567-89ab-cdef-0123-456789abcdef"
        );
        assert_eq!(uuid_from_hex("short"), "short");
    }
}
