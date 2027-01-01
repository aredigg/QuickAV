//! Routing and handlers of the native API.

use std::sync::Arc;
use std::time::Duration;

use quickav_core::{Category, ClientCapabilities, build_info};
use quickav_http::{Body, Method, Request, Response, Source, Status, percent_decode, range};
use quickav_library::{
    Access, BackgroundScope, ItemId, ItemSummary, Library, LibraryError, ListOptions, Page,
    Playback, ProfileId, Sort, StateUpdate,
};
use quickav_media::{Probe, Regrouped, SegmentLimits, Segmented};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::sync::{broadcast, mpsc};

use crate::dto::{
    AlbumEntry, CategoryEntry, ChangeEntry, CodecList, ErrorBody, FilterChoicesEntry, GroupEntry,
    HiddenChange, ItemDetail, ItemEntry, NewProfile, PinEntry, PlaybackReport, ProfileChange,
    ProfileEntry, SegmentsFrom, ServerInfo, SessionCreated, SessionRequest, StateChange,
    StateEntry, Unlocked, WatchedChange,
};
use crate::events::{Event, EventHub, sse_message};
use crate::guard::{HostPolicy, is_json_write};
use crate::hls;
use crate::layouts::Layouts;
use crate::session::{ClientInfo, Session, SessionStore};
use crate::unlock::{UNLOCK_DURATION, UnlockStore};

/// The API version served under `/api/v1`.
pub const API_VERSION: u32 = 1;
/// The request header carrying the session token.
pub const SESSION_HEADER: &str = "X-QuickAV-Session";
/// The request header carrying a PIN unlock token.
pub const UNLOCK_HEADER: &str = "X-QuickAV-Unlock";
/// The cookie carrying a PIN unlock token, for players: they let an app add cookies to
/// their requests, but not headers. The server never sets it, so browsers never have it.
pub const UNLOCK_COOKIE: &str = "QuickAV-Unlock";
/// Default page size of list endpoints.
const DEFAULT_LIMIT: u32 = 100;
/// Largest page size a client may request.
const MAX_LIMIT: u32 = 1000;
/// Largest embedded image served.
const MAX_ARTWORK_BYTES: u64 = 32 * 1024 * 1024;
/// Interval of keep-alive comments on event streams.
const EVENT_PING: Duration = Duration::from_secs(30);

/// Identity and policies of the API.
#[derive(Clone, Debug)]
pub struct ApiConfig {
    /// The server name shown to clients.
    pub name: String,
    /// A stable identifier of this installation.
    pub server_id: String,
    /// Accepted `Host` header values.
    pub hosts: HostPolicy,
    /// Idle expiry of sessions.
    pub session_expiry: Duration,
}

/// An error answered as JSON.
#[derive(Debug)]
pub struct ApiError {
    /// The HTTP status.
    status: Status,
    /// The stable error code.
    code: &'static str,
    /// The explanation.
    message: String,
}

impl ApiError {
    /// Creates an error.
    fn new(status: Status, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }

    /// 404 for a missing resource.
    fn not_found(what: &str) -> Self {
        Self::new(Status::NOT_FOUND, "not_found", format!("{what} not found"))
    }

    /// 400 for an invalid parameter or body.
    fn bad_request(message: impl Into<String>) -> Self {
        Self::new(Status::BAD_REQUEST, "bad_request", message)
    }

    /// Converts the error into a JSON response.
    fn into_response(self) -> Response {
        json(
            self.status,
            &ErrorBody {
                error: self.code,
                message: self.message,
            },
        )
    }
}

impl From<LibraryError> for ApiError {
    /// Maps library errors to statuses.
    fn from(error: LibraryError) -> Self {
        match error {
            LibraryError::ProfileExists(_) => {
                Self::new(Status::CONFLICT, "profile_exists", error.to_string())
            }
            LibraryError::InvalidProfileName => {
                Self::new(Status::UNPROCESSABLE, "invalid_name", error.to_string())
            }
            LibraryError::InvalidProfileEmoji => {
                Self::new(Status::UNPROCESSABLE, "invalid_emoji", error.to_string())
            }
            LibraryError::ProfileRequired => {
                Self::new(Status::BAD_REQUEST, "profile_required", error.to_string())
            }
            other => Self::new(Status::INTERNAL_ERROR, "internal", other.to_string()),
        }
    }
}

/// Result of a handler.
type ApiResult = Result<Response, ApiError>;

/// Serializes a value as a JSON response.
fn json<T: Serialize>(status: Status, value: &T) -> Response {
    match serde_json::to_vec(value) {
        Ok(body) => Response::new(status).bytes("application/json", body),
        Err(_) => Response::error(Status::INTERNAL_ERROR),
    }
}

/// Parses a JSON request body.
fn body<T: DeserializeOwned>(request: &Request) -> Result<T, ApiError> {
    serde_json::from_slice(&request.body)
        .map_err(|error| ApiError::bad_request(format!("invalid JSON body: {error}")))
}

/// Parses an optional numeric query parameter.
fn query_number<T: std::str::FromStr>(
    request: &Request,
    name: &str,
) -> Result<Option<T>, ApiError> {
    request
        .query_param(name)
        .map(|value| {
            value
                .parse()
                .map_err(|_| ApiError::bad_request(format!("invalid {name}")))
        })
        .transpose()
}

/// Reads `offset` and `limit` query parameters.
fn page(request: &Request) -> Result<Page, ApiError> {
    let offset = query_number(request, "offset")?.unwrap_or(0);
    let limit = query_number(request, "limit")?
        .unwrap_or(DEFAULT_LIMIT)
        .min(MAX_LIMIT);
    Ok(Page::new(offset, limit))
}

/// Parses an optional on/off query parameter (`1`, `true`, `0`, `false`); absent is off.
fn query_flag(request: &Request, name: &str) -> Result<bool, ApiError> {
    match request.query_param(name) {
        None | Some("0" | "false") => Ok(false),
        Some("1" | "true") => Ok(true),
        Some(_) => Err(ApiError::bad_request(format!("invalid {name}"))),
    }
}

/// Reads the sorting and filter query parameters of a list (decision Q-API-8): `sort`
/// (`title` or `date`), `reverse`, `genre`, `uhd`, `hdr`, `person`, `decade` (its first
/// year), `unwatched` and `favorites` (with `profile`).
fn list_options(request: &Request) -> Result<ListOptions, ApiError> {
    let sort = match request.query_param("sort") {
        None => Sort::Natural,
        Some("title") => Sort::Title,
        Some("date") => Sort::Date,
        Some(_) => return Err(ApiError::bad_request("invalid sort")),
    };
    let decade = query_number::<u16>(request, "decade")?;
    if decade.is_some_and(|decade| decade % 10 != 0) {
        return Err(ApiError::bad_request("invalid decade"));
    }
    let text = |name: &str| {
        request
            .query_param(name)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    Ok(ListOptions {
        sort,
        reverse: query_flag(request, "reverse")?,
        genre: text("genre"),
        uhd: query_flag(request, "uhd")?,
        hdr: query_flag(request, "hdr")?,
        person: text("person"),
        decade,
        unwatched: query_flag(request, "unwatched")?,
        favorites: query_flag(request, "favorites")?,
        profile: query_number::<i64>(request, "profile")?.map(ProfileId),
    })
}

/// The page to ask the library for. With `?playable=only` the unplayable items are dropped
/// by the API after the query, so the whole list is fetched and paged afterwards (see
/// [`Api::items_window`]); otherwise the library pages.
fn fetch_page(request: &Request, page: Page) -> Page {
    if request.query_param("playable") == Some("only") {
        Page::ALL
    } else {
        page
    }
}

/// Parses a numeric path segment.
fn number<T: std::str::FromStr>(segment: &str, what: &str) -> Result<T, ApiError> {
    segment.parse().map_err(|_| ApiError::not_found(what))
}

/// From where on a client gets videos in segments; the usual limits when it gave no ID.
fn segment_limits(
    library: &Library,
    client: &ClientInfo,
) -> quickav_library::Result<SegmentLimits> {
    client.place().map_or_else(
        || Ok(SegmentLimits::default()),
        |place| library.segment_limits(place),
    )
}

/// Answers with content of `size` bytes, or the part of it the request asks for. `body` gives
/// the bytes from an offset with a length.
fn ranged(
    request: &Request,
    content_type: &str,
    size: u64,
    body: impl FnOnce(u64, u64) -> Body,
) -> Response {
    let mut response = match range::evaluate(request.headers.get("range"), size) {
        range::RangeOutcome::Full => {
            let mut response = Response::new(Status::OK);
            response.body = body(0, size);
            response
        }
        range::RangeOutcome::Partial { start, end } => {
            let mut response = Response::new(Status::PARTIAL_CONTENT)
                .header("Content-Range", format!("bytes {start}-{end}/{size}"));
            response.body = body(start, end - start + 1);
            response
        }
        range::RangeOutcome::Unsatisfiable => {
            return Response::new(Status::RANGE_NOT_SATISFIABLE)
                .header("Content-Range", format!("bytes */{size}"));
        }
    };
    response.headers.set("Content-Type", content_type);
    response.headers.set("Accept-Ranges", "bytes");
    response
}

/// Splits the raw request target into percent-decoded path segments (decoding after
/// splitting keeps an encoded `/` inside a show or album name).
fn segments(target: &str) -> Vec<String> {
    let path = match target.find("://") {
        Some(scheme) => target[scheme + 3..]
            .find('/')
            .map_or("/", |index| &target[scheme + 3 + index..]),
        None => target,
    };
    let path = path.split('?').next().unwrap_or("");
    path.split('/')
        .filter(|segment| !segment.is_empty())
        .map(|segment| percent_decode(segment, false))
        .collect()
}

/// The native QuickAV API.
pub struct Api {
    /// The library.
    library: Arc<Library>,
    /// Registered client sessions.
    sessions: SessionStore,
    /// The change feed.
    events: Arc<EventHub>,
    /// PIN unlock tokens.
    unlocks: UnlockStore,
    /// Regrouped orders of the files streamed last.
    layouts: Arc<Layouts<Regrouped>>,
    /// Segments of the videos streamed last.
    segmented: Arc<Layouts<Segmented>>,
    /// Identity and policies.
    config: ApiConfig,
}

impl Api {
    /// Creates the API over a library.
    #[must_use]
    pub fn new(library: Arc<Library>, events: Arc<EventHub>, config: ApiConfig) -> Self {
        let sessions = SessionStore::new(config.session_expiry, 1024);
        Self {
            library,
            sessions,
            events,
            unlocks: UnlockStore::default(),
            layouts: Arc::default(),
            segmented: Arc::default(),
            config,
        }
    }

    /// Returns whether a request path belongs to this API.
    #[must_use]
    pub fn handles(path: &str) -> bool {
        path == "/api" || path.starts_with("/api/")
    }

    /// Runs blocking library work on the blocking thread pool.
    async fn blocking<T, F>(&self, work: F) -> Result<T, ApiError>
    where
        T: Send + 'static,
        F: FnOnce(&Library) -> quickav_library::Result<T> + Send + 'static,
    {
        let library = Arc::clone(&self.library);
        tokio::task::spawn_blocking(move || work(&library))
            .await
            .map_err(|_| ApiError::new(Status::INTERNAL_ERROR, "internal", "library task failed"))?
            .map_err(ApiError::from)
    }

    /// Handles one API request: guards first, then routing.
    pub async fn handle(&self, request: Request) -> Response {
        if !self.config.hosts.allows(request.headers.get("host")) {
            return ApiError::new(
                Status::FORBIDDEN,
                "host_not_allowed",
                "this host name is not accepted; add it to \"hostnames\" in the server configuration",
            )
            .into_response();
        }
        if !is_json_write(&request) {
            return ApiError::new(
                Status::UNSUPPORTED_MEDIA_TYPE,
                "json_required",
                "request bodies must be application/json",
            )
            .into_response();
        }
        match self.route(&request).await {
            Ok(response) => response.header("Cache-Control", "no-store"),
            Err(error) => error.into_response(),
        }
    }

    /// Looks up the session named in the request, if any.
    ///
    /// # Errors
    ///
    /// 404 `unknown_session` when a token is sent but unknown (the client re-registers).
    fn capabilities(&self, request: &Request) -> Result<Option<ClientCapabilities>, ApiError> {
        Ok(self.session(request)?.map(|session| session.capabilities))
    }

    /// The session named in the request, if any.
    ///
    /// # Errors
    ///
    /// The same as [`capabilities`](Self::capabilities).
    fn session(&self, request: &Request) -> Result<Option<Session>, ApiError> {
        let Some(token) = request.headers.get(SESSION_HEADER) else {
            return Ok(None);
        };
        match self.sessions.get(token) {
            Some(session) => Ok(Some(session)),
            None => Err(ApiError::new(
                Status::NOT_FOUND,
                "unknown_session",
                "unknown or expired session; register again",
            )),
        }
    }

    /// Dispatches on the first path segment after `/api/v1` to a resource router.
    async fn route(&self, request: &Request) -> ApiResult {
        let segments = segments(&request.target);
        let parts: Vec<&str> = segments.iter().map(String::as_str).collect();
        let Some(path) = parts.strip_prefix(&["api", "v1"]) else {
            return Err(ApiError::not_found("endpoint"));
        };
        let access = self.access(request).await?;
        match path.first().copied() {
            Some("server" | "codecs" | "sessions" | "events" | "unlock") => {
                self.route_service(request, path, access).await
            }
            Some("categories" | "shows" | "channels") => {
                self.route_video(request, path, access).await
            }
            Some("albums" | "artists" | "recent" | "search") => {
                self.route_music_and_search(request, path, access).await
            }
            Some("items" | "duplicates") => self.route_items(request, path, access).await,
            Some("profiles") => self.route_profiles(request, path, access).await,
            _ => Err(ApiError::not_found("endpoint")),
        }
    }

    /// Server info, codec list, sessions and the event stream.
    async fn route_service(&self, request: &Request, path: &[&str], access: Access) -> ApiResult {
        let method = &request.method;
        let get = matches!(method, Method::Get | Method::Head);
        match (method, path) {
            (_, ["server"]) if get => self.server_info(request).await,
            (Method::Post, ["unlock"]) => self.unlock(request).await,
            (_, ["codecs"]) if get => {
                let codecs = self.blocking(move |library| library.codecs(access)).await?;
                Ok(json(
                    Status::OK,
                    &CodecList {
                        codecs: codecs.into_iter().collect(),
                    },
                ))
            }
            (Method::Post, ["sessions"]) => self.create_session(request).await,
            (Method::Delete, ["sessions", token]) => {
                if self.sessions.remove(token) {
                    Ok(Response::new(Status::NO_CONTENT))
                } else {
                    Err(ApiError::not_found("session"))
                }
            }
            (_, ["events"]) if get => Ok(self.event_stream(request)),
            (_, [..]) if get => Err(ApiError::not_found("endpoint")),
            _ => Err(ApiError::new(
                Status::METHOD_NOT_ALLOWED,
                "method_not_allowed",
                "method not allowed here",
            )),
        }
    }

    /// Categories, shows and channels.
    async fn route_video(&self, request: &Request, path: &[&str], access: Access) -> ApiResult {
        let method = &request.method;
        let get = matches!(method, Method::Get | Method::Head);
        match (method, path) {
            (_, ["categories"]) if get => {
                let counts = self
                    .blocking(move |library| library.category_counts(access))
                    .await?;
                let entries: Vec<CategoryEntry> = counts
                    .into_iter()
                    .map(|(category, count)| CategoryEntry {
                        id: category.id().to_owned(),
                        title: category.label().to_owned(),
                        count,
                    })
                    .collect();
                Ok(json(Status::OK, &entries))
            }
            (_, ["categories", category, "items"]) if get => {
                let category =
                    Category::from_id(category).ok_or_else(|| ApiError::not_found("category"))?;
                let (page, options) = (page(request)?, list_options(request)?);
                let fetch = fetch_page(request, page);
                let items = self
                    .blocking(move |library| library.list_items(category, &options, fetch, access))
                    .await?;
                self.items_window(request, items, page).await
            }
            (_, ["categories", category, "filters"]) if get => {
                let category =
                    Category::from_id(category).ok_or_else(|| ApiError::not_found("category"))?;
                let choices = self
                    .blocking(move |library| library.filter_choices(category, access))
                    .await?;
                Ok(json(Status::OK, &FilterChoicesEntry::from(choices)))
            }
            (_, ["shows"]) if get => {
                let options = list_options(request)?;
                self.groups(move |library| library.list_shows(&options, access))
                    .await
            }
            (_, ["shows", show, "seasons"]) if get => {
                let show = (*show).to_owned();
                self.groups(move |library| library.seasons(&show, access))
                    .await
            }
            (_, ["shows", show, "episodes"]) if get => {
                let show = (*show).to_owned();
                let options = list_options(request)?;
                let items = self
                    .blocking(move |library| library.list_show_episodes(&show, &options, access))
                    .await?;
                self.items(request, items).await
            }
            (_, ["shows", show, "seasons", season, "episodes"]) if get => {
                let (show, season) = ((*show).to_owned(), number::<u32>(season, "season")?);
                let options = list_options(request)?;
                let items = self
                    .blocking(move |library| library.list_episodes(&show, season, &options, access))
                    .await?;
                self.items(request, items).await
            }
            (_, ["channels"]) if get => {
                let options = list_options(request)?;
                self.groups(move |library| library.list_channels(&options, access))
                    .await
            }
            (_, ["channels", channel, "groupings"]) if get => {
                let channel = (*channel).to_owned();
                self.groups(move |library| library.channel_groupings(&channel, access))
                    .await
            }
            (_, ["channels", channel, "episodes"]) if get => {
                let channel = (*channel).to_owned();
                let grouping = request.query_param("grouping").map(str::to_owned);
                let (page, options) = (page(request)?, list_options(request)?);
                let fetch = fetch_page(request, page);
                let items = self
                    .blocking(move |library| {
                        library.list_channel_episodes(
                            &channel,
                            grouping.as_deref(),
                            &options,
                            fetch,
                            access,
                        )
                    })
                    .await?;
                self.items_window(request, items, page).await
            }
            (_, [..]) if get => Err(ApiError::not_found("endpoint")),
            _ => Err(ApiError::new(
                Status::METHOD_NOT_ALLOWED,
                "method_not_allowed",
                "method not allowed here",
            )),
        }
    }

    /// Albums, artists, recently added and search.
    async fn route_music_and_search(
        &self,
        request: &Request,
        path: &[&str],
        access: Access,
    ) -> ApiResult {
        let method = &request.method;
        let get = matches!(method, Method::Get | Method::Head);
        match (method, path) {
            (_, ["albums"]) if get => {
                let page = page(request)?;
                let albums = self
                    .blocking(move |library| library.albums(page, access))
                    .await?;
                Ok(json(
                    Status::OK,
                    &albums.iter().map(AlbumEntry::from).collect::<Vec<_>>(),
                ))
            }
            (_, ["albums", artist, album, "tracks"]) if get => {
                let (artist, album) = ((*artist).to_owned(), (*album).to_owned());
                let items = self
                    .blocking(move |library| library.album_tracks(&artist, &album, access))
                    .await?;
                self.items(request, items).await
            }
            (_, ["artists"]) if get => self.groups(move |library| library.artists(access)).await,
            (_, ["artists", artist, "videos"]) if get => {
                let artist = (*artist).to_owned();
                let items = self
                    .blocking(move |library| library.music_videos(&artist, access))
                    .await?;
                self.items(request, items).await
            }
            (_, ["recent"]) if get => {
                let category = match request.query_param("category") {
                    Some(id) => Some(
                        Category::from_id(id)
                            .ok_or_else(|| ApiError::bad_request("unknown category"))?,
                    ),
                    None => None,
                };
                let limit = query_number(request, "limit")?
                    .unwrap_or(DEFAULT_LIMIT)
                    .min(MAX_LIMIT);
                let fetch = fetch_page(request, Page::new(0, limit)).limit;
                let items = self
                    .blocking(move |library| library.recently_added(category, fetch, access))
                    .await?;
                self.items_window(request, items, Page::new(0, limit)).await
            }
            (_, ["search"]) if get => {
                let query = request.query_param("q").unwrap_or("").to_owned();
                let limit = query_number(request, "limit")?
                    .unwrap_or(DEFAULT_LIMIT)
                    .min(MAX_LIMIT);
                let fetch = fetch_page(request, Page::new(0, limit)).limit;
                let items = self
                    .blocking(move |library| library.search(&query, fetch, access))
                    .await?;
                self.items_window(request, items, Page::new(0, limit)).await
            }
            (_, [..]) if get => Err(ApiError::not_found("endpoint")),
            _ => Err(ApiError::new(
                Status::METHOD_NOT_ALLOWED,
                "method_not_allowed",
                "method not allowed here",
            )),
        }
    }

    /// Item details, streams, artwork, hiding and duplicates.
    async fn route_items(&self, request: &Request, path: &[&str], access: Access) -> ApiResult {
        let method = &request.method;
        let get = matches!(method, Method::Get | Method::Head);
        match (method, path) {
            (_, ["duplicates"]) if get => {
                let groups = self
                    .blocking(move |library| library.duplicates(access))
                    .await?;
                let groups: Vec<Vec<ItemEntry>> = groups
                    .iter()
                    .map(|group| group.iter().map(ItemEntry::from).collect())
                    .collect();
                Ok(json(Status::OK, &groups))
            }
            (_, ["items", id]) if get => {
                self.item_detail(request, ItemId(number(id, "item")?), access)
                    .await
            }
            (_, ["items", id, "stream"]) if get => {
                self.stream(request, ItemId(number(id, "item")?), access)
                    .await
            }
            (_, ["items", id, "hls", address @ ..]) if get => {
                self.hls(request, ItemId(number(id, "item")?), address, access)
                    .await
            }
            (_, ["items", id, "artwork"]) if get => {
                self.artwork(request, ItemId(number(id, "item")?), access)
                    .await
            }
            (_, ["items", id, "background"]) if get => {
                self.background(request, ItemId(number(id, "item")?), access)
                    .await
            }
            (Method::Post, ["items", id, "playback"]) => {
                self.add_playback(request, ItemId(number(id, "item")?), access)
                    .await
            }
            (Method::Put, ["items", id, "hidden"]) => {
                let (id, change) = (ItemId(number(id, "item")?), body::<HiddenChange>(request)?);
                if !self
                    .blocking(move |library| library.set_hidden(id, change.hidden))
                    .await?
                {
                    return Err(ApiError::not_found("item"));
                }
                self.publish_library_update().await;
                Ok(Response::new(Status::NO_CONTENT))
            }
            (_, [..]) if get => Err(ApiError::not_found("endpoint")),
            _ => Err(ApiError::new(
                Status::METHOD_NOT_ALLOWED,
                "method_not_allowed",
                "method not allowed here",
            )),
        }
    }

    /// Profiles and their item state.
    async fn route_profiles(&self, request: &Request, path: &[&str], access: Access) -> ApiResult {
        let method = &request.method;
        let get = matches!(method, Method::Get | Method::Head);
        match (method, path) {
            (_, ["profiles"]) if get => {
                let profiles = self.blocking(Library::profiles).await?;
                Ok(json(
                    Status::OK,
                    &profiles.iter().map(ProfileEntry::from).collect::<Vec<_>>(),
                ))
            }
            (Method::Post, ["profiles"]) => {
                let new = body::<NewProfile>(request)?;
                let profile = self
                    .blocking(move |library| {
                        library.create_profile_with_emoji(&new.name, new.emoji.as_deref())
                    })
                    .await?;
                self.events.publish(Event::Profiles);
                Ok(json(Status::CREATED, &ProfileEntry::from(&profile)))
            }
            (Method::Patch, ["profiles", id]) => {
                let (id, change) = (
                    ProfileId(number(id, "profile")?),
                    body::<ProfileChange>(request)?,
                );
                if change.name.is_none() && change.emoji.is_none() {
                    return Err(ApiError::bad_request("give a name, an emoji or both"));
                }
                let found = self
                    .blocking(move |library| {
                        library.update_profile(id, change.name.as_deref(), change.emoji.as_deref())
                    })
                    .await?;
                if !found {
                    return Err(ApiError::not_found("profile"));
                }
                self.events.publish(Event::Profiles);
                Ok(Response::new(Status::NO_CONTENT))
            }
            (Method::Delete, ["profiles", id]) => {
                let id = ProfileId(number(id, "profile")?);
                if !self
                    .blocking(move |library| library.delete_profile(id))
                    .await?
                {
                    return Err(ApiError::not_found("profile"));
                }
                self.events.publish(Event::Profiles);
                Ok(Response::new(Status::NO_CONTENT))
            }
            (_, ["profiles", id, "continue"]) if get => {
                let (id, limit) = (
                    ProfileId(number(id, "profile")?),
                    query_number(request, "limit")?.unwrap_or(20),
                );
                let rows = self
                    .blocking(move |library| library.continue_watching(id, limit, access))
                    .await?;
                self.items_with_state(request, rows).await
            }
            (_, ["profiles", id, "favorites"]) if get => {
                let id = ProfileId(number(id, "profile")?);
                let rows = self
                    .blocking(move |library| library.favorites(id, access))
                    .await?;
                self.items_with_state(request, rows).await
            }
            (_, ["profiles", id, "up-next"]) if get => {
                let (id, limit) = (
                    ProfileId(number(id, "profile")?),
                    query_number(request, "limit")?.unwrap_or(20),
                );
                let items = self
                    .blocking(move |library| library.up_next(id, limit, access))
                    .await?;
                self.items(request, items).await
            }
            (_, ["profiles", profile, "items", item, "state"]) if get => {
                self.get_state(profile, item).await
            }
            (Method::Put, ["profiles", profile, "items", item, "state"]) => {
                self.put_state(request, profile, item).await
            }
            (Method::Post, ["profiles", profile, "state"]) => {
                self.mark_watched(request, profile).await
            }
            (_, [..]) if get => Err(ApiError::not_found("endpoint")),
            _ => Err(ApiError::new(
                Status::METHOD_NOT_ALLOWED,
                "method_not_allowed",
                "method not allowed here",
            )),
        }
    }

    /// `GET /api/v1/profiles/{profile}/items/{item}/state`.
    async fn get_state(&self, profile: &str, item: &str) -> ApiResult {
        let (profile, item) = (
            ProfileId(number(profile, "profile")?),
            ItemId(number(item, "item")?),
        );
        let state = self
            .blocking(move |library| {
                library
                    .profile(profile)?
                    .map(|_| library.item_state(profile, item))
                    .transpose()
            })
            .await?
            .ok_or_else(|| ApiError::not_found("profile"))?;
        Ok(json(Status::OK, &StateEntry::from(state)))
    }

    /// `PUT /api/v1/profiles/{profile}/items/{item}/state`.
    async fn put_state(&self, request: &Request, profile: &str, item: &str) -> ApiResult {
        let (profile, item) = (
            ProfileId(number(profile, "profile")?),
            ItemId(number(item, "item")?),
        );
        let change = body::<StateChange>(request)?;
        let position = match change.position_seconds {
            Some(seconds) if seconds.is_finite() && seconds >= 0.0 => {
                Some(Duration::from_secs_f64(seconds))
            }
            Some(_) => {
                return Err(ApiError::bad_request(
                    "positionSeconds must be a non-negative number",
                ));
            }
            None => None,
        };
        let update = StateUpdate {
            position,
            watched: change.watched,
            favorite: change.favorite,
        };
        let state = self
            .blocking(move |library| library.update_item_state(profile, item, update))
            .await?
            .ok_or_else(|| ApiError::not_found("profile or item"))?;
        self.events.publish(Event::ItemState {
            profile: profile.0,
            item: item.0,
        });
        Ok(json(Status::OK, &StateEntry::from(state)))
    }

    /// `POST /api/v1/profiles/{profile}/state`: marks many items watched or unwatched at
    /// once (the watched toggle of show, season and channel pages). Answers how many were
    /// marked; items that do not exist are skipped. One `state` event without an item
    /// tells clients.
    async fn mark_watched(&self, request: &Request, profile: &str) -> ApiResult {
        let profile = ProfileId(number(profile, "profile")?);
        let change = body::<WatchedChange>(request)?;
        let items: Vec<ItemId> = change.items.into_iter().map(ItemId).collect();
        let marked = self
            .blocking(move |library| library.set_watched(profile, &items, change.watched))
            .await?
            .ok_or_else(|| ApiError::not_found("profile"))?;
        if marked > 0 {
            self.events
                .publish(Event::ItemStates { profile: profile.0 });
        }
        Ok(json(Status::OK, &serde_json::json!({ "marked": marked })))
    }

    /// Whether a request carries a valid unlock token, as a header or as a cookie.
    fn is_unlocked(&self, request: &Request) -> bool {
        let header = request.headers.get(UNLOCK_HEADER);
        let cookie = request.headers.get("Cookie").and_then(|cookies| {
            cookies
                .split(';')
                .filter_map(|cookie| cookie.trim().split_once('='))
                .find_map(|(name, value)| (name == UNLOCK_COOKIE).then_some(value))
        });
        [header, cookie]
            .into_iter()
            .flatten()
            .any(|token| self.unlocks.is_valid(token))
    }

    /// Decides the access level of a request: full when no PIN is set or the request
    /// carries a valid unlock token, restricted otherwise.
    async fn access(&self, request: &Request) -> Result<Access, ApiError> {
        if self.is_unlocked(request) {
            return Ok(Access::Full);
        }
        let pin = self.blocking(Library::has_pin).await?;
        Ok(if pin {
            Access::Restricted
        } else {
            Access::Full
        })
    }

    /// `POST /api/v1/unlock`: checks the PIN and issues a 24-hour unlock token.
    async fn unlock(&self, request: &Request) -> ApiResult {
        let peer = request.peer.ip();
        if self.unlocks.is_throttled(peer) {
            return Err(ApiError::new(
                Status::TOO_MANY_REQUESTS,
                "too_many_attempts",
                "too many wrong PINs; wait a minute",
            ));
        }
        let pin = body::<PinEntry>(request)?.pin;
        if !self.blocking(Library::has_pin).await? {
            return Err(ApiError::new(
                Status::CONFLICT,
                "no_pin",
                "this server has no PIN",
            ));
        }
        if !self
            .blocking(move |library| library.verify_pin(&pin))
            .await?
        {
            self.unlocks.record_failure(peer);
            return Err(ApiError::new(Status::FORBIDDEN, "wrong_pin", "wrong PIN"));
        }
        let token = self.unlocks.issue().map_err(|error| {
            ApiError::new(Status::INTERNAL_ERROR, "internal", error.to_string())
        })?;
        Ok(json(
            Status::OK,
            &Unlocked {
                token,
                expires_in_seconds: UNLOCK_DURATION.as_secs(),
            },
        ))
    }

    /// `GET /api/v1/server`.
    async fn server_info(&self, request: &Request) -> ApiResult {
        let update_id = self.blocking(Library::update_id).await?;
        let pin_required = self.blocking(Library::has_pin).await?;
        let unlocked = self.is_unlocked(request);
        Ok(json(
            Status::OK,
            &ServerInfo {
                name: self.config.name.clone(),
                id: self.config.server_id.clone(),
                version: build_info::VERSION.to_owned(),
                api_version: API_VERSION,
                update_id,
                pin_required,
                unlocked,
            },
        ))
    }

    /// `POST /api/v1/items/{id}/playback`: remembers how an item played on this device.
    async fn add_playback(&self, request: &Request, id: ItemId, access: Access) -> ApiResult {
        let report = body::<PlaybackReport>(request)?;
        let client = self.session(request)?.map(|session| session.client);
        let found = self
            .blocking(move |library| {
                let Some(item) = library.item(id, access)? else {
                    return Ok(false);
                };
                if let Some(place) = client.as_ref().and_then(ClientInfo::place) {
                    let playback = Playback {
                        item: id,
                        size: SegmentLimits::of(&item.info),
                        seconds: report.seconds,
                        stalls: report.stalls,
                        segments: report.segments,
                    };
                    library.add_playback(place, &playback)?;
                }
                Ok(true)
            })
            .await?;
        if found {
            Ok(Response::new(Status::NO_CONTENT))
        } else {
            Err(ApiError::not_found("item"))
        }
    }

    /// `POST /api/v1/sessions`: the handshake. The client says what it can play and where it
    /// is, and learns from where on it gets videos in segments there.
    async fn create_session(&self, request: &Request) -> ApiResult {
        let registration = body::<SessionRequest>(request)?;
        let client = registration.client.clone();
        let limits = self
            .blocking(move |library| segment_limits(library, &client))
            .await?;
        let token = self
            .sessions
            .register(registration.client, registration.capabilities)
            .map_err(|error| {
                ApiError::new(Status::INTERNAL_ERROR, "internal", error.to_string())
            })?;
        Ok(json(
            Status::CREATED,
            &SessionCreated {
                session: token,
                idle_expiry_seconds: self.config.session_expiry.as_secs(),
                segments_from: SegmentsFrom {
                    seconds: limits.seconds,
                    bitrate: limits.bitrate,
                },
            },
        ))
    }

    /// Answers a list of groups.
    async fn groups<F>(&self, query: F) -> ApiResult
    where
        F: FnOnce(&Library) -> quickav_library::Result<Vec<quickav_library::Group>>
            + Send
            + 'static,
    {
        let groups = self.blocking(query).await?;
        Ok(json(
            Status::OK,
            &groups.iter().map(GroupEntry::from).collect::<Vec<_>>(),
        ))
    }

    /// Answers a list of items, adding playability (with a session), the profile's state
    /// (with `?profile=`), and dropping unplayable items with `?playable=only`.
    async fn items(&self, request: &Request, items: Vec<ItemSummary>) -> ApiResult {
        self.items_window(request, items, Page::ALL).await
    }

    /// Like [`items`](Self::items) for a list fetched with [`fetch_page`]: with
    /// `?playable=only` the whole list was fetched, so `page` is taken after the unplayable
    /// items are dropped and pages stay full.
    async fn items_window(
        &self,
        request: &Request,
        items: Vec<ItemSummary>,
        page: Page,
    ) -> ApiResult {
        let mut entries: Vec<ItemEntry> = items.iter().map(ItemEntry::from).collect();
        if let Some(capabilities) = self.capabilities(request)? {
            let ids: Vec<ItemId> = items.iter().map(|item| item.id).collect();
            let infos = self
                .blocking(move |library| library.media_infos(&ids))
                .await?;
            for entry in &mut entries {
                entry.playable = Some(
                    infos
                        .get(&ItemId(entry.id))
                        .is_some_and(|info| capabilities.evaluate(info).playable),
                );
            }
            if request.query_param("playable") == Some("only") {
                entries.retain(|entry| entry.playable == Some(true));
            }
        }
        if request.query_param("playable") == Some("only") {
            entries = entries
                .into_iter()
                .skip(usize::try_from(page.offset).unwrap_or(usize::MAX))
                .take(usize::try_from(page.limit).unwrap_or(usize::MAX))
                .collect();
        }
        if let Some(profile) = query_number::<i64>(request, "profile")? {
            let ids: Vec<ItemId> = entries.iter().map(|entry| ItemId(entry.id)).collect();
            let states = self
                .blocking(move |library| {
                    ids.iter()
                        .map(|&id| library.item_state(ProfileId(profile), id))
                        .collect::<Result<Vec<_>, _>>()
                })
                .await?;
            for (entry, state) in entries.iter_mut().zip(states) {
                entry.state = Some(StateEntry::from(state));
            }
        }
        Ok(json(Status::OK, &entries))
    }

    /// Answers a list of items that already carry the profile's state.
    async fn items_with_state(
        &self,
        request: &Request,
        rows: Vec<(ItemSummary, quickav_library::ItemState)>,
    ) -> ApiResult {
        // Unplayable items may be dropped from the answer, so states go by item ID.
        let states: std::collections::HashMap<i64, quickav_library::ItemState> = rows
            .iter()
            .map(|(item, state)| (item.id.0, *state))
            .collect();
        let items = rows.into_iter().map(|(item, _)| item).collect();
        let response = self.items(request, items).await?;
        // Re-serialize with state attached (cheap: lists are short).
        let Body::Bytes(bytes) = response.body else {
            return Ok(response);
        };
        let mut entries: Vec<serde_json::Value> =
            serde_json::from_slice(&bytes).map_err(|error| {
                ApiError::new(Status::INTERNAL_ERROR, "internal", error.to_string())
            })?;
        for entry in &mut entries {
            let state = entry["id"].as_i64().and_then(|id| states.get(&id));
            if let (Some(state), Some(object)) = (state, entry.as_object_mut())
                && let Ok(state) = serde_json::to_value(StateEntry::from(*state))
            {
                object.insert("state".to_owned(), state);
            }
        }
        Ok(json(Status::OK, &entries))
    }

    /// `GET /api/v1/items/{id}`.
    async fn item_detail(&self, request: &Request, id: ItemId, access: Access) -> ApiResult {
        let session = self.session(request)?;
        let (client, capabilities) = session
            .map(|session| (session.client, session.capabilities))
            .unzip();
        let client = client.unwrap_or_default();
        let (item, segments) = self
            .blocking(move |library| {
                let Some(item) = library.item(id, access)? else {
                    return Ok(None);
                };
                // Worked out anew each time: what just happened counts at once.
                let segments = Segmented::suits(&item.info)
                    && (segment_limits(library, &client)?.reached_by(&item.info)
                        || match client.place() {
                            Some(place) => library.stalls_often(place, id)?,
                            None => false,
                        });
                Ok(Some((item, segments)))
            })
            .await?
            .ok_or_else(|| ApiError::not_found("item"))?;
        let mut detail = ItemDetail::new(&item);
        detail.hls = segments;
        if let Some(capabilities) = capabilities {
            let playability = capabilities.evaluate(&item.info);
            detail.item.playable = Some(playability.playable);
            detail.playability = Some(playability);
        }
        if let Some(profile) = query_number::<i64>(request, "profile")? {
            let state = self
                .blocking(move |library| library.item_state(ProfileId(profile), id))
                .await?;
            detail.item.state = Some(StateEntry::from(state));
        }
        Ok(json(Status::OK, &detail))
    }

    /// `GET /api/v1/items/{id}/stream`: the file, with byte ranges.
    ///
    /// Nothing is transcoded. Videos that switch between picture and sound for every frame
    /// are sent with the same samples in longer groups, because Apple's player loses their
    /// sound over `AirPlay` (see [`quickav_media::Regrouped`]).
    async fn stream(&self, request: &Request, id: ItemId, access: Access) -> ApiResult {
        let item = self
            .blocking(move |library| library.item(id, access))
            .await?
            .ok_or_else(|| ApiError::not_found("item"))?;
        let path = item.path.clone();
        let layouts = Arc::clone(&self.layouts);
        let (file, layout) = tokio::task::spawn_blocking(move || {
            let file = std::fs::File::open(&path)?;
            let layout = layouts.of(&path, &file, |file| {
                Regrouped::plan(file, Probe::default().limits())
                    .ok()
                    .flatten()
            });
            Ok::<_, std::io::Error>((file, layout))
        })
        .await
        .map_err(|_| ApiError::new(Status::INTERNAL_ERROR, "internal", "open task failed"))?
        .map_err(|_| ApiError::not_found("media file"))?;
        let size = file
            .metadata()
            .map_err(|_| ApiError::not_found("media file"))?
            .len();
        let audio_only = !item.info.has_video();
        let content_type = if audio_only { "audio/mp4" } else { "video/mp4" };
        let body = |offset, length| match layout {
            Some(layout) => Body::Source {
                source: Source::new(move |buf, at| layout.read_exact_at(&file, buf, at)),
                offset,
                length,
            },
            None => Body::File {
                file,
                offset,
                length,
            },
        };
        Ok(ranged(request, content_type, size, body))
    }

    /// `GET /api/v1/items/{id}/hls/…`: the video in segments (HTTP Live Streaming), for
    /// players that cannot take the file: playlists, segments, subtitles and chapters.
    ///
    /// Nothing is transcoded (see [`quickav_media::Segmented`]). When a file turns out not to
    /// be fit for it, the main playlist's address leads to the file itself.
    async fn hls(
        &self,
        request: &Request,
        id: ItemId,
        address: &[&str],
        access: Access,
    ) -> ApiResult {
        let item = self
            .blocking(move |library| library.item(id, access))
            .await?
            .ok_or_else(|| ApiError::not_found("item"))?;
        let segmented = Arc::clone(&self.segmented);
        let wanted: Vec<String> = address.iter().map(|&part| part.to_owned()).collect();
        let part = tokio::task::spawn_blocking(move || {
            let file = std::fs::File::open(&item.path)?;
            let video = segmented.of(&item.path, &file, |file| {
                Segmented::plan(file, &item.info, Probe::default().limits())
                    .ok()
                    .flatten()
            });
            let Some(video) = video else {
                return Ok::<_, std::io::Error>(None);
            };
            let address: Vec<&str> = wanted.iter().map(String::as_str).collect();
            let part = hls::part(&video, file, &address).map_err(std::io::Error::other)?;
            Ok(Some(part))
        })
        .await
        .map_err(|_| ApiError::new(Status::INTERNAL_ERROR, "internal", "segment task failed"))?
        .map_err(|_| ApiError::not_found("media file"))?;
        match part {
            Some(Some(part)) => Ok(ranged(
                request,
                part.content_type,
                part.length,
                |offset, length| Body::Source {
                    source: part.source,
                    offset,
                    length,
                },
            )),
            None if address == ["main.m3u8"] => {
                Ok(Response::new(Status::FOUND).header("Location", "../stream"))
            }
            _ => Err(ApiError::not_found("segment")),
        }
    }

    /// `GET /api/v1/items/{id}/artwork[?index=n]`: an embedded cover image.
    async fn artwork(&self, request: &Request, id: ItemId, access: Access) -> ApiResult {
        let index: usize = query_number(request, "index")?.unwrap_or(0);
        let item = self
            .blocking(move |library| library.item(id, access))
            .await?
            .ok_or_else(|| ApiError::not_found("item"))?;
        let art = *item
            .info
            .metadata
            .artwork
            .get(index)
            .ok_or_else(|| ApiError::not_found("artwork"))?;
        if art.length > MAX_ARTWORK_BYTES {
            return Err(ApiError::new(
                Status::CONTENT_TOO_LARGE,
                "too_large",
                "embedded image is too large",
            ));
        }
        let path = item.path.clone();
        let bytes = tokio::task::spawn_blocking(move || -> std::io::Result<Vec<u8>> {
            use std::os::unix::fs::FileExt;
            let file = std::fs::File::open(path)?;
            let mut buffer = vec![0_u8; usize::try_from(art.length).unwrap_or(0)];
            file.read_exact_at(&mut buffer, art.offset)?;
            Ok(buffer)
        })
        .await
        .map_err(|_| ApiError::new(Status::INTERNAL_ERROR, "internal", "read task failed"))?
        .map_err(|_| ApiError::not_found("artwork"))?;
        Ok(Response::new(Status::OK)
            .bytes(art.format.mime_type(), bytes)
            .header("Cache-Control", "max-age=86400"))
    }

    /// `GET /api/v1/items/{id}/background[?for=item|show|channel|album|artist]`: the
    /// background image beside the media for the item, or for its show, channel, album or
    /// artist (decision Q-MEDIA-2c).
    async fn background(&self, request: &Request, id: ItemId, access: Access) -> ApiResult {
        let scope = match request.query_param("for").unwrap_or("item") {
            "item" => BackgroundScope::Item,
            "show" | "channel" | "album" => BackgroundScope::Group,
            "artist" => BackgroundScope::Artist,
            _ => {
                return Err(ApiError::bad_request(
                    "for must be item, show, channel, album or artist",
                ));
            }
        };
        let background = self
            .blocking(move |library| library.background(id, scope, access))
            .await?
            .ok_or_else(|| ApiError::not_found("background"))?;
        if background.size > MAX_ARTWORK_BYTES {
            return Err(ApiError::new(
                Status::CONTENT_TOO_LARGE,
                "too_large",
                "background image is too large",
            ));
        }
        let path = background.path.clone();
        let bytes = tokio::task::spawn_blocking(move || std::fs::read(path))
            .await
            .map_err(|_| ApiError::new(Status::INTERNAL_ERROR, "internal", "read task failed"))?
            .map_err(|_| ApiError::not_found("background"))?;
        Ok(Response::new(Status::OK)
            .bytes(background.format.mime_type(), bytes)
            .header("Cache-Control", "max-age=3600"))
    }

    /// Publishes the current update ID after a change made through the API.
    async fn publish_library_update(&self) {
        if let Ok(update_id) = self.blocking(Library::update_id).await {
            self.events.publish(Event::Library(update_id));
        }
    }

    /// `GET /api/v1/events`: the Server-Sent Events change feed.
    ///
    /// Starts with a `hello` event carrying the current update ID. With `Last-Event-ID`
    /// (or `?since=`), every change after that ID is replayed first; if the change log no
    /// longer reaches back that far, a `reset` event tells the client to reload. Then
    /// `item`, `codecs`, `profiles` and `state` events follow as they happen, with a
    /// comment line every 30 seconds to keep the connection alive.
    fn event_stream(&self, request: &Request) -> Response {
        let since: Option<u64> = request
            .headers
            .get("last-event-id")
            .or_else(|| request.query_param("since"))
            .and_then(|value| value.trim().parse().ok());
        let (sender, receiver) = mpsc::channel(16);
        let subscription = self.events.subscribe();
        let library = Arc::clone(&self.library);
        tokio::spawn(feed_events(library, subscription, sender, since));
        let mut response = Response::new(Status::OK)
            .header("Content-Type", "text/event-stream")
            .header("Cache-Control", "no-store")
            .header("X-Accel-Buffering", "no");
        response.body = Body::Stream {
            chunks: receiver,
            length: None,
        };
        response
    }
}

/// Feeds one event stream until the client disconnects.
async fn feed_events(
    library: Arc<Library>,
    mut subscription: broadcast::Receiver<Event>,
    sender: mpsc::Sender<Vec<u8>>,
    since: Option<u64>,
) {
    let current = {
        let library = Arc::clone(&library);
        tokio::task::spawn_blocking(move || library.update_id())
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or(0)
    };
    let hello = format!("{{\"updateId\":{current}}}");
    if sender
        .send(sse_message(None, "hello", &hello))
        .await
        .is_err()
    {
        return;
    }
    let mut cursor = since.unwrap_or(current);
    if since.is_some() && !catch_up(&library, &sender, &mut cursor).await {
        return;
    }
    let mut ping = tokio::time::interval(EVENT_PING);
    ping.tick().await;
    loop {
        let message = tokio::select! {
            () = sender.closed() => return,
            _ = ping.tick() => b": ping\n\n".to_vec(),
            event = subscription.recv() => match event {
                Ok(Event::Library(_)) | Err(broadcast::error::RecvError::Lagged(_)) => {
                    if !catch_up(&library, &sender, &mut cursor).await {
                        return;
                    }
                    continue;
                }
                Ok(Event::Codecs) => sse_message(None, "codecs", "{}"),
                Ok(Event::Profiles) => sse_message(None, "profiles", "{}"),
                Ok(Event::ItemState { profile, item }) => {
                    sse_message(None, "state", &format!("{{\"profile\":{profile},\"item\":{item}}}"))
                }
                Ok(Event::ItemStates { profile }) => {
                    sse_message(None, "state", &format!("{{\"profile\":{profile}}}"))
                }
                Err(broadcast::error::RecvError::Closed) => return,
            },
        };
        if sender.send(message).await.is_err() {
            return;
        }
    }
}

/// Sends every change after `cursor` and advances it; sends `reset` when the log no longer
/// reaches back to the cursor. Returns `false` when the client is gone.
async fn catch_up(
    library: &Arc<Library>,
    sender: &mpsc::Sender<Vec<u8>>,
    cursor: &mut u64,
) -> bool {
    let mut first = true;
    loop {
        let after = *cursor;
        let library = Arc::clone(library);
        let changes = tokio::task::spawn_blocking(move || library.changes_since(after, 500))
            .await
            .ok()
            .and_then(Result::ok);
        let Some(changes) = changes else { return true };
        if changes.is_empty() {
            return true;
        }
        if first && after > 0 && changes[0].seq > after + 1 {
            let reset = format!(
                "{{\"updateId\":{}}}",
                changes.last().map_or(after, |change| change.seq)
            );
            if sender
                .send(sse_message(None, "reset", &reset))
                .await
                .is_err()
            {
                return false;
            }
        }
        first = false;
        for change in &changes {
            let data = serde_json::to_string(&ChangeEntry::from(change)).unwrap_or_default();
            if sender
                .send(sse_message(Some(change.seq), "item", &data))
                .await
                .is_err()
            {
                return false;
            }
            *cursor = change.seq;
        }
    }
}

/// Unit tests for path handling.
#[cfg(test)]
mod tests {
    use super::{Api, segments};

    /// Segments are decoded after splitting, so encoded slashes stay inside a segment.
    #[test]
    fn segments_keep_encoded_slashes() {
        assert_eq!(
            segments("/api/v1/albums/AC%2FDC/Back%20in%20Black/tracks?x=1"),
            ["api", "v1", "albums", "AC/DC", "Back in Black", "tracks"]
        );
        assert_eq!(
            segments("http://host:9393/api/v1/server"),
            ["api", "v1", "server"]
        );
        assert_eq!(segments("//api///v1/"), ["api", "v1"]);
    }

    /// Only `/api` paths belong to the API.
    #[test]
    fn handles_api_paths() {
        assert!(Api::handles("/api/v1/server"));
        assert!(!Api::handles("/apis"));
        assert!(!Api::handles("/dlna/description.xml"));
    }
}
