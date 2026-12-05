use std::path::{Path, PathBuf};
use std::time::Duration;

use hmac::{Hmac, Mac};
use http::header::{CACHE_CONTROL, CONTENT_TYPE};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use time::{OffsetDateTime, format_description::FormatItem, macros::format_description};
use topcoat::{
    Result,
    context::{Cx, context},
    router::{
        Body, BodyLimit,
        content::Json,
        error::{bad_request, internal_server_error, not_found, unauthorized},
        raw_path_params,
        request::Bytes,
        response::Response,
        route,
    },
};
use url::{Host, Url};

use crate::{Media, RateLimiter, User, current_user, db, now};

pub(crate) const MEDIA_CONTAINER_OVERHEAD: u64 = 32;
const DEFAULT_MAX_MB: u64 = 50;
const MAX_MAX_MB: u64 = 200;
const MAX_NAME_CIPHER_BYTES: usize = 4_096;
const MAX_PENDING_UPLOADS: usize = 20;
const PRESIGN_SECONDS: u64 = 600;
const DOWNLOAD_SECONDS: u64 = 300;
const VERIFY_SECONDS: u64 = 60;
const DELETE_SECONDS: u64 = 60;
const MAX_MEDIA_BODY: usize = (MAX_MAX_MB as usize) * 1024 * 1024 + 4_096;

pub(crate) const IMAGE_MIMES: &[&str] = &[
    "image/jpeg",
    "image/png",
    "image/gif",
    "image/webp",
    "image/avif",
];
pub(crate) const VIDEO_MIMES: &[&str] = &["video/mp4", "video/webm", "video/ogg"];
pub(crate) const AUDIO_MIMES: &[&str] = &[
    "audio/mpeg",
    "audio/mp4",
    "audio/ogg",
    "audio/wav",
    "audio/x-wav",
    "audio/webm",
];

const AMZ_DATE: &[FormatItem<'static>] =
    format_description!("[year][month][day]T[hour][minute][second]Z");
const AWS_ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

#[derive(Clone)]
pub(crate) struct MediaStore {
    backend: Backend,
    max_bytes: u64,
}

#[derive(Clone)]
enum Backend {
    R2(R2Config),
    Local(PathBuf),
    Disabled,
}

#[derive(Clone)]
struct R2Config {
    access_key: String,
    secret_key: String,
    bucket: String,
    endpoint: String,
    region: String,
}

#[derive(Serialize)]
pub(crate) struct UploadTarget {
    url: String,
    method: &'static str,
    headers: Vec<(String, String)>,
}

#[derive(Deserialize)]
pub(crate) struct PresignRequest {
    kind: String,
    mime: String,
    size: u64,
    name: String,
}

#[derive(Serialize)]
struct PresignResponse {
    id: u64,
    upload: UploadTarget,
}

#[derive(Serialize)]
struct MediaMeta {
    id: u64,
    kind: String,
    mime: String,
    size_bytes: i64,
    name: String,
    created_at: i64,
}

#[derive(Deserialize)]
pub(crate) struct CompleteRequest {
    bytes: u64,
}

#[derive(Serialize)]
struct DownloadResponse {
    url: String,
    expires_in: u64,
}

impl MediaStore {
    pub(crate) fn from_env() -> Self {
        let max_mb = std::env::var("MEDIA_MAX_MB")
            .ok()
            .and_then(|value| value.trim().parse::<u64>().ok())
            .unwrap_or(DEFAULT_MAX_MB)
            .clamp(1, MAX_MAX_MB);
        let max_bytes = max_mb * 1024 * 1024;

        let access_key = env_nonempty("R2_ACCESS_KEY_ID");
        let secret_key = env_nonempty("R2_SECRET_ACCESS_KEY");
        let bucket = env_nonempty("R2_BUCKET");
        let account_id = env_nonempty("R2_ACCOUNT_ID");
        let endpoint = env_nonempty("R2_ENDPOINT");

        let any_r2 = access_key.is_some()
            || secret_key.is_some()
            || bucket.is_some()
            || account_id.is_some()
            || endpoint.is_some();

        if any_r2 {
            let access_key = access_key.expect("R2_ACCESS_KEY_ID is required with R2 storage");
            let secret_key =
                secret_key.expect("R2_SECRET_ACCESS_KEY is required with R2 storage");
            let bucket = bucket.expect("R2_BUCKET is required with R2 storage");
            let endpoint = match endpoint {
                Some(endpoint) => endpoint.trim_end_matches('/').to_owned(),
                None => {
                    let account_id = account_id.expect(
                        "set R2_ENDPOINT, or set R2_ACCOUNT_ID to derive the Cloudflare endpoint",
                    );
                    format!("https://{account_id}.r2.cloudflarestorage.com")
                }
            };
            validate_endpoint(&endpoint);
            let region = env_nonempty("R2_REGION").unwrap_or_else(|| "auto".to_owned());
            return Self {
                backend: Backend::R2(R2Config {
                    access_key,
                    secret_key,
                    bucket,
                    endpoint,
                    region,
                }),
                max_bytes,
            };
        }

        let explicit_local = env_nonempty("MEDIA_LOCAL_DIR");
        let local_allowed = explicit_local.is_some() || is_loopback_url(&crate::app_url());
        if !local_allowed {
            return Self {
                backend: Backend::Disabled,
                max_bytes,
            };
        }

        let dir = explicit_local
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("media"));
        if let Err(error) = std::fs::create_dir_all(&dir) {
            panic!("could not create media directory {}: {error}", dir.display());
        }
        Self {
            backend: Backend::Local(dir),
            max_bytes,
        }
    }

    pub(crate) fn label(&self) -> &'static str {
        match self.backend {
            Backend::R2(_) => "cloudflare-r2",
            Backend::Local(_) => "local-disk",
            Backend::Disabled => "disabled",
        }
    }

    pub(crate) fn enabled(&self) -> bool {
        !matches!(self.backend, Backend::Disabled)
    }

    pub(crate) fn max_bytes(&self) -> u64 {
        self.max_bytes
    }

    pub(crate) fn connect_origin(&self) -> Option<String> {
        let Backend::R2(config) = &self.backend else {
            return None;
        };
        let url = Url::parse(&config.endpoint).ok()?;
        let host = authority_host(&url)?;
        Some(format!("{}://{host}", url.scheme()))
    }

    pub(crate) fn object_key(&self, user_id: u64) -> String {
        format!("media/{user_id}/{}", uuid::Uuid::new_v4().simple())
    }

    pub(crate) fn upload_target(
        &self,
        id: u64,
        key: &str,
    ) -> std::result::Result<UploadTarget, String> {
        match &self.backend {
            Backend::R2(config) => Ok(UploadTarget {
                url: config.presign("PUT", key, PRESIGN_SECONDS)?,
                method: "PUT",
                headers: Vec::new(),
            }),
            Backend::Local(_) => Ok(UploadTarget {
                url: format!("/api/media/{id}/blob"),
                method: "PUT",
                headers: vec![("Content-Type".to_owned(), "application/octet-stream".to_owned())],
            }),
            Backend::Disabled => Err("media storage is not configured".to_owned()),
        }
    }

    pub(crate) fn download_url(
        &self,
        id: u64,
        key: &str,
    ) -> std::result::Result<String, String> {
        match &self.backend {
            Backend::R2(config) => config.presign("GET", key, DOWNLOAD_SECONDS),
            Backend::Local(_) => Ok(format!("/api/media/{id}/blob")),
            Backend::Disabled => Err("media storage is not configured".to_owned()),
        }
    }

    pub(crate) async fn verify_object(
        &self,
        key: &str,
    ) -> std::result::Result<u64, String> {
        match &self.backend {
            Backend::R2(config) => {
                let url = config.presign("HEAD", key, VERIFY_SECONDS)?;
                tokio::task::spawn_blocking(move || {
                    let response = http_agent()
                        .head(&url)
                        .call()
                        .map_err(|error| format!("R2 HEAD failed: {error}"))?;
                    if !response.status().is_success() {
                        return Err(format!("R2 HEAD returned {}", response.status()));
                    }
                    response
                        .headers()
                        .get("content-length")
                        .and_then(|value| value.to_str().ok())
                        .and_then(|value| value.parse::<u64>().ok())
                        .ok_or_else(|| "R2 did not report an object size".to_owned())
                })
                .await
                .map_err(|error| format!("R2 HEAD task failed: {error}"))?
            }
            Backend::Local(dir) => {
                let path = local_path(dir, key)?;
                let info = tokio::fs::metadata(&path)
                    .await
                    .map_err(|error| format!("local media stat failed: {error}"))?;
                Ok(info.len())
            }
            Backend::Disabled => Err("media storage is not configured".to_owned()),
        }
    }

    pub(crate) async fn delete_object(&self, key: &str) -> std::result::Result<(), String> {
        match &self.backend {
            Backend::R2(config) => {
                let url = config.presign("DELETE", key, DELETE_SECONDS)?;
                tokio::task::spawn_blocking(move || {
                    match http_agent().delete(&url).call() {
                        Ok(_) => Ok(()),
                        Err(ureq::Error::StatusCode(404)) => Ok(()),
                        Err(error) => Err(format!("R2 DELETE failed: {error}")),
                    }
                })
                .await
                .map_err(|error| format!("R2 DELETE task failed: {error}"))?
            }
            Backend::Local(dir) => {
                let path = local_path(dir, key)?;
                match tokio::fs::remove_file(&path).await {
                    Ok(()) => Ok(()),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    Err(error) => Err(format!("local media delete failed: {error}")),
                }
            }
            Backend::Disabled => Err("media storage is not configured".to_owned()),
        }
    }

    pub(crate) async fn save_local(
        &self,
        key: &str,
        bytes: &[u8],
    ) -> std::result::Result<(), String> {
        let Backend::Local(dir) = &self.backend else {
            return Err("local media storage is not active".to_owned());
        };
        let path = local_path(dir, key)?;
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|error| format!("local media directory failed: {error}"))?;
        }
        tokio::fs::write(&path, bytes)
            .await
            .map_err(|error| format!("local media write failed: {error}"))
    }

    pub(crate) async fn read_local(
        &self,
        key: &str,
    ) -> std::result::Result<Option<Vec<u8>>, String> {
        let Backend::Local(dir) = &self.backend else {
            return Err("local media storage is not active".to_owned());
        };
        let path = local_path(dir, key)?;
        match tokio::fs::read(&path).await {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(format!("local media read failed: {error}")),
        }
    }

    pub(crate) fn is_local(&self) -> bool {
        matches!(self.backend, Backend::Local(_))
    }
}

impl R2Config {
    fn presign(
        &self,
        method: &str,
        key: &str,
        expires: u64,
    ) -> std::result::Result<String, String> {
        let path = format!(
            "/{}/{}",
            encode_segment(&self.bucket),
            encode_key(key)
        );
        self.presign_at(method, &path, expires, OffsetDateTime::now_utc())
    }

    fn presign_at(
        &self,
        method: &str,
        path: &str,
        expires: u64,
        at: OffsetDateTime,
    ) -> std::result::Result<String, String> {
        let endpoint =
            Url::parse(&self.endpoint).map_err(|error| format!("invalid R2 endpoint: {error}"))?;
        let host = authority_host(&endpoint)
            .ok_or_else(|| "R2 endpoint has no host".to_owned())?;
        let date = at
            .format(AMZ_DATE)
            .map_err(|error| format!("could not format signing date: {error}"))?;
        let short_date = date
            .get(0..8)
            .ok_or_else(|| "signing date was too short".to_owned())?;
        let scope = format!("{short_date}/{}/s3/aws4_request", self.region);
        let credential = format!("{}/{}", self.access_key, scope);

        let mut query = vec![
            (
                "X-Amz-Algorithm".to_owned(),
                "AWS4-HMAC-SHA256".to_owned(),
            ),
            ("X-Amz-Credential".to_owned(), credential),
            ("X-Amz-Date".to_owned(), date.clone()),
            ("X-Amz-Expires".to_owned(), expires.to_string()),
            ("X-Amz-SignedHeaders".to_owned(), "host".to_owned()),
        ];
        query.sort_by(|left, right| left.0.cmp(&right.0));
        let canonical_query = query
            .iter()
            .map(|(name, value)| {
                format!("{}={}", encode_segment(name), encode_segment(value))
            })
            .collect::<Vec<_>>()
            .join("&");

        let canonical_request = format!(
            "{method}\n{path}\n{canonical_query}\nhost:{host}\n\nhost\nUNSIGNED-PAYLOAD"
        );
        let hashed_request = crate::hex_encode(&Sha256::digest(canonical_request.as_bytes()));
        let string_to_sign = format!("AWS4-HMAC-SHA256\n{date}\n{scope}\n{hashed_request}");
        let signature = crate::hex_encode(&signing_key(
            &self.secret_key,
            short_date,
            &self.region,
            &string_to_sign,
        ));

        Ok(format!(
            "{}://{host}{path}?{canonical_query}&X-Amz-Signature={signature}",
            endpoint.scheme()
        ))
    }
}

fn signing_key(secret: &str, date: &str, region: &str, string_to_sign: &str) -> Vec<u8> {
    let mut prefix = b"AWS4".to_vec();
    prefix.extend_from_slice(secret.as_bytes());
    let date_key = hmac(&prefix, date.as_bytes());
    let region_key = hmac(&date_key, region.as_bytes());
    let service_key = hmac(&region_key, b"s3");
    let signing_key = hmac(&service_key, b"aws4_request");
    hmac(&signing_key, string_to_sign.as_bytes())
}

fn hmac(key: &[u8], value: &[u8]) -> Vec<u8> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(value);
    mac.finalize().into_bytes().to_vec()
}

fn encode_segment(value: &str) -> String {
    utf8_percent_encode(value, AWS_ENCODE_SET).to_string()
}

fn encode_key(key: &str) -> String {
    key.split('/').map(encode_segment).collect::<Vec<_>>().join("/")
}

fn authority_host(url: &Url) -> Option<String> {
    let host = match url.host()? {
        Host::Domain(domain) => domain.to_owned(),
        Host::Ipv4(address) => address.to_string(),
        Host::Ipv6(address) => format!("[{address}]"),
    };
    Some(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host,
    })
}

fn validate_endpoint(endpoint: &str) {
    let url = Url::parse(endpoint).unwrap_or_else(|error| {
        panic!("R2_ENDPOINT must be an absolute URL: {error}")
    });
    if url.scheme() != "https" && !is_loopback_url(endpoint) {
        panic!("R2_ENDPOINT must use https unless it points at localhost");
    }
    if url.path() != "/" && !url.path().is_empty() {
        panic!("R2_ENDPOINT must not include a path; set the bucket with R2_BUCKET");
    }
    if url.host().is_none() {
        panic!("R2_ENDPOINT must include a host");
    }
}

fn is_loopback_url(value: &str) -> bool {
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    match url.host() {
        Some(Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        None => false,
    }
}

fn env_nonempty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .into()
}

fn local_path(dir: &Path, key: &str) -> std::result::Result<PathBuf, String> {
    if key.is_empty()
        || key.starts_with('/')
        || key
            .split('/')
            .any(|segment| segment.is_empty() || segment == "." || segment == "..")
    {
        return Err("invalid media object key".to_owned());
    }
    Ok(dir.join(key))
}

pub(crate) fn kind_for_mime(mime: &str) -> Option<&'static str> {
    if IMAGE_MIMES.contains(&mime) {
        Some("image")
    } else if VIDEO_MIMES.contains(&mime) {
        Some("video")
    } else if AUDIO_MIMES.contains(&mime) {
        Some("audio")
    } else {
        None
    }
}

pub(crate) fn accept_for(kind: &str) -> &'static str {
    match kind {
        "image" => ".jpg,.jpeg,.png,.gif,.webp,.avif,image/jpeg,image/png,image/gif,image/webp,image/avif",
        "video" => ".mp4,.webm,.ogv,video/mp4,video/webm,video/ogg",
        _ => ".mp3,.m4a,.wav,.ogg,.oga,.weba,audio/mpeg,audio/mp4,audio/wav,audio/x-wav,audio/ogg,audio/webm",
    }
}

pub(crate) fn store(cx: &Cx) -> MediaStore {
    context::<MediaStore>(cx).clone()
}

pub(crate) fn enabled(cx: &Cx) -> bool {
    store(cx).enabled()
}

pub(crate) fn max_bytes(cx: &Cx) -> u64 {
    store(cx).max_bytes()
}

pub(crate) fn max_mb(cx: &Cx) -> u64 {
    max_bytes(cx) / (1024 * 1024)
}

fn media_id(cx: &Cx) -> Result<u64> {
    raw_path_params(cx)
        .find_map(|(name, value)| (name == "media_id").then(|| value.as_str()))
        .and_then(|value| value.parse::<u64>().ok())
        .ok_or_else(|| bad_request("invalid media id").into())
}

async fn signed_in(cx: &Cx) -> Result<User> {
    current_user(cx)
        .await?
        .ok_or_else(|| unauthorized().into())
}

async fn owned_media(cx: &Cx, user_id: u64, id: u64) -> Result<Option<Media>> {
    let mut db = db(cx);
    let media = match Media::get_by_id(&mut db, id).await {
        Ok(media) => media,
        Err(error) if error.is_record_not_found() => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    Ok((media.user_id == user_id).then_some(media))
}

fn meta(media: &Media) -> MediaMeta {
    MediaMeta {
        id: media.id,
        kind: media.kind.clone(),
        mime: media.mime.clone(),
        size_bytes: media.size_bytes,
        name: media.name.clone(),
        created_at: media.created_at,
    }
}

fn json_no_store<T: Serialize>(value: &T) -> Result<Response> {
    let mut response = Response::new(Body::from(serde_json::to_vec(value)?));
    response.headers_mut().insert(
        CONTENT_TYPE,
        http::HeaderValue::from_static("application/json"),
    );
    response
        .headers_mut()
        .insert(CACHE_CONTROL, http::HeaderValue::from_static("no-store"));
    Ok(response)
}

#[route(POST "/api/media/presign")]
pub(crate) async fn presign(
    cx: &Cx,
    Json(body): Json<PresignRequest>,
) -> Result<Response> {
    let user = signed_in(cx).await?;
    let store = store(cx);
    if !store.enabled() {
        return Err(bad_request("media storage is not configured on this server").into());
    }
    if !context::<RateLimiter>(cx).allow(
        &format!("media-presign:user:{}", user.id),
        120,
        60 * 60,
    ) {
        return Err(bad_request("too many media uploads; try again later").into());
    }

    let mime = body
        .mime
        .trim()
        .to_ascii_lowercase()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_owned();
    let Some(kind) = kind_for_mime(&mime) else {
        return Err(bad_request("that file type is not supported").into());
    };
    if kind != body.kind {
        return Err(bad_request("the file type does not match the media kind").into());
    }
    if body.size == 0 || body.size > store.max_bytes() {
        return Err(bad_request("that file is too large").into());
    }
    if !crate::journal::valid_ciphertext(&body.name, MAX_NAME_CIPHER_BYTES) {
        return Err(bad_request("the encrypted media name is malformed").into());
    }

    let mut db = db(cx);
    let pending = Media::filter(Media::fields().user_id().eq(user.id))
        .filter(Media::fields().ready().eq(false))
        .filter(Media::fields().created_at().gt(now() - 60 * 60))
        .count()
        .exec(&mut db)
        .await?;
    if pending >= MAX_PENDING_UPLOADS as u64 {
        return Err(bad_request("too many unfinished uploads; try again later").into());
    }

    let object_key = store.object_key(user.id);
    let media = toasty::create!(Media {
        user_id: user.id,
        entry_id: Option::<u64>::None,
        object_key,
        kind: kind.to_owned(),
        mime,
        name: body.name,
        size_bytes: body.size as i64,
        created_at: now(),
        ready: false,
    })
    .exec(&mut db)
    .await?;

    let upload = store.upload_target(media.id, &media.object_key).map_err(|error| {
        eprintln!("media presign failed: {error}");
        bad_request("the media upload could not be prepared")
    })?;
    json_no_store(&PresignResponse {
        id: media.id,
        upload,
    })
}

#[route(POST "/api/media/{media_id}/complete")]
pub(crate) async fn complete(
    cx: &Cx,
    Json(body): Json<CompleteRequest>,
) -> Result<Response> {
    let user = signed_in(cx).await?;
    let id = media_id(cx)?;
    let Some(mut media) = owned_media(cx, user.id, id).await? else {
        return Err(not_found().into());
    };
    if media.ready {
        return json_no_store(&meta(&media));
    }
    if media.entry_id.is_some() {
        return Err(bad_request("this media is already attached").into());
    }
    let store = store(cx);
    let actual = store.verify_object(&media.object_key).await.map_err(|error| {
        eprintln!("media verify failed: {error}");
        bad_request("the media upload could not be verified")
    })?;
    let limit = store.max_bytes() + MEDIA_CONTAINER_OVERHEAD + 4_096;
    if body.bytes == 0 || body.bytes > limit || actual != body.bytes {
        return Err(bad_request("the uploaded media size did not match").into());
    }

    media.ready = true;
    let mut db = db(cx);
    toasty::update!(media {
        ready: true
    })
    .exec(&mut db)
    .await?;
    json_no_store(&meta(&media))
}

#[route(GET "/api/media/{media_id}")]
pub(crate) async fn metadata(cx: &Cx) -> Result<Response> {
    let user = signed_in(cx).await?;
    let id = media_id(cx)?;
    let Some(media) = owned_media(cx, user.id, id).await? else {
        return Err(not_found().into());
    };
    if !media.ready {
        return Err(not_found().into());
    }
    json_no_store(&meta(&media))
}

#[route(GET "/api/media/{media_id}/url")]
pub(crate) async fn download(cx: &Cx) -> Result<Response> {
    let user = signed_in(cx).await?;
    let id = media_id(cx)?;
    let Some(media) = owned_media(cx, user.id, id).await? else {
        return Err(not_found().into());
    };
    if !media.ready {
        return Err(not_found().into());
    }
    let url = store(cx)
        .download_url(media.id, &media.object_key)
        .map_err(|error| {
            eprintln!("media download URL failed: {error}");
            internal_server_error(std::io::Error::other("media storage error"))
        })?;
    json_no_store(&DownloadResponse {
        url,
        expires_in: DOWNLOAD_SECONDS,
    })
}

#[route(DELETE "/api/media/{media_id}")]
pub(crate) async fn delete_media(cx: &Cx) -> Result<http::StatusCode> {
    let user = signed_in(cx).await?;
    let id = media_id(cx)?;
    let Some(media) = owned_media(cx, user.id, id).await? else {
        return Err(not_found().into());
    };
    let store = store(cx);
    if media.ready {
        store.delete_object(&media.object_key).await.map_err(|error| {
            eprintln!("media object delete failed: {error}");
            internal_server_error(std::io::Error::other("media storage error"))
        })?;
    }
    let mut db = db(cx);
    media.delete().exec(&mut db).await?;
    Ok(http::StatusCode::NO_CONTENT)
}

#[route(PUT "/api/media/{media_id}/blob", with(BodyLimit::max(MAX_MEDIA_BODY)))]
pub(crate) async fn put_local_blob(cx: &Cx, bytes: Bytes) -> Result<http::StatusCode> {
    let user = signed_in(cx).await?;
    let id = media_id(cx)?;
    let Some(media) = owned_media(cx, user.id, id).await? else {
        return Err(not_found().into());
    };
    if media.ready {
        return Err(bad_request("this media is already complete").into());
    }
    let store = store(cx);
    if !store.is_local() {
        return Err(not_found().into());
    }
    let limit = (store.max_bytes() + MEDIA_CONTAINER_OVERHEAD + 4_096) as usize;
    if bytes.is_empty() || bytes.len() > limit {
        return Err(bad_request("the uploaded media size was invalid").into());
    }
    store
        .save_local(&media.object_key, &bytes)
        .await
        .map_err(|error| {
            eprintln!("local media write failed: {error}");
            internal_server_error(std::io::Error::other("media storage error"))
        })?;
    Ok(http::StatusCode::NO_CONTENT)
}

#[route(GET "/api/media/{media_id}/blob")]
pub(crate) async fn get_local_blob(cx: &Cx) -> Result<Response> {
    let user = signed_in(cx).await?;
    let id = media_id(cx)?;
    let Some(media) = owned_media(cx, user.id, id).await? else {
        return Err(not_found().into());
    };
    if !media.ready {
        return Err(not_found().into());
    }
    let store = store(cx);
    if !store.is_local() {
        return Err(not_found().into());
    }
    let Some(bytes) = store
        .read_local(&media.object_key)
        .await
        .map_err(|error| {
            eprintln!("local media read failed: {error}");
            internal_server_error(std::io::Error::other("media storage error"))
        })?
    else {
        return Err(not_found().into());
    };
    let mut response = Response::new(Body::from(bytes));
    response.headers_mut().insert(
        CONTENT_TYPE,
        http::HeaderValue::from_static("application/octet-stream"),
    );
    response
        .headers_mut()
        .insert(CACHE_CONTROL, http::HeaderValue::from_static("private, no-store"));
    Ok(response)
}

pub(crate) fn parse_media_ids(value: Option<&str>) -> Vec<u64> {
    let mut seen = std::collections::HashSet::new();
    value
        .unwrap_or_default()
        .split(',')
        .filter_map(|value| value.trim().parse::<u64>().ok())
        .filter(|id| *id > 0 && seen.insert(*id))
        .take(200)
        .collect()
}

pub(crate) async fn attach_to_entry(
    cx: &Cx,
    user_id: u64,
    entry_id: u64,
    ids: &[u64],
) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let mut db = db(cx);
    for id in ids {
        let media = match Media::get_by_id(&mut db, *id).await {
            Ok(media) => media,
            Err(error) if error.is_record_not_found() => continue,
            Err(error) => return Err(error.into()),
        };
        if media.user_id != user_id || !media.ready || media.entry_id == Some(entry_id) {
            continue;
        }
        let mut media = media;
        toasty::update!(media {
            entry_id: Some(entry_id)
        })
        .exec(&mut db)
        .await?;
    }
    Ok(())
}

pub(crate) async fn delete_for_entry(cx: &Cx, user_id: u64, entry_id: u64) -> Result<()> {
    let store = store(cx);
    let mut db = db(cx);
    let media = Media::filter(Media::fields().user_id().eq(user_id))
        .filter(Media::fields().entry_id().eq(Some(entry_id)))
        .exec(&mut db)
        .await?;
    for item in media {
        if item.ready
            && let Err(error) = store.delete_object(&item.object_key).await
        {
            eprintln!("media object cleanup failed: {error}");
        }
        item.delete().exec(&mut db).await?;
    }
    Ok(())
}

pub(crate) async fn delete_for_user(cx: &Cx, user_id: u64) -> Result<()> {
    let store = store(cx);
    let mut db = db(cx);
    let media = Media::filter(Media::fields().user_id().eq(user_id))
        .exec(&mut db)
        .await?;
    for item in media {
        if item.ready
            && let Err(error) = store.delete_object(&item.object_key).await
        {
            eprintln!("media object cleanup failed: {error}");
        }
        item.delete().exec(&mut db).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        MediaStore, R2Config, accept_for, kind_for_mime, local_path, parse_media_ids,
    };
    use time::OffsetDateTime;

    #[test]
    fn presign_matches_aws_reference() {
        let config = R2Config {
            access_key: "AKIAIOSFODNN7EXAMPLE".to_owned(),
            secret_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".to_owned(),
            bucket: String::new(),
            endpoint: "https://examplebucket.s3.amazonaws.com".to_owned(),
            region: "us-east-1".to_owned(),
        };
        let at = OffsetDateTime::from_unix_timestamp(1_369_353_600).unwrap();
        let url = config
            .presign_at("GET", "/test.txt", 86_400, at)
            .unwrap();
        assert!(
            url.contains(
                "X-Amz-Signature=aeeed9bbccd4d02ee5c0109b86d86835f995330da4c265957d157751f604d404"
            ),
            "{url}"
        );
        assert!(url.contains("X-Amz-Credential=AKIAIOSFODNN7EXAMPLE%2F20130524%2Fus-east-1%2Fs3%2Faws4_request"));
        assert!(url.ends_with("&X-Amz-Signature=aeeed9bbccd4d02ee5c0109b86d86835f995330da4c265957d157751f604d404"));
    }

    #[test]
    fn mime_types_map_to_expected_kinds() {
        assert_eq!(kind_for_mime("image/png"), Some("image"));
        assert_eq!(kind_for_mime("video/webm"), Some("video"));
        assert_eq!(kind_for_mime("audio/mpeg"), Some("audio"));
        assert_eq!(kind_for_mime("text/html"), None);
        assert_eq!(kind_for_mime("image/svg+xml"), None);
        assert!(accept_for("image").contains("image/png"));
        assert!(accept_for("video").contains("video/mp4"));
        assert!(accept_for("audio").contains("audio/mpeg"));
    }

    #[test]
    fn media_ids_are_parsed_and_deduped() {
        assert_eq!(parse_media_ids(Some("3, 1,3, 2, bad, 0, 4")), vec![3, 1, 2, 4]);
        assert!(parse_media_ids(None).is_empty());
    }

    #[test]
    fn object_keys_cannot_escape_the_media_directory() {
        let dir = std::path::Path::new("/tmp/media");
        assert!(local_path(dir, "../secret").is_err());
        assert!(local_path(dir, "/etc/passwd").is_err());
        assert!(local_path(dir, "media//x").is_err());
        assert!(local_path(dir, "media/1/abc").is_ok());
    }

    #[tokio::test]
    async fn local_store_round_trips_an_object() {
        let dir = std::env::temp_dir().join(format!("prefill-media-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = MediaStore {
            backend: super::Backend::Local(dir.clone()),
            max_bytes: 10 * 1024 * 1024,
        };
        assert!(store.is_local());
        assert!(
            store
                .verify_object("media/1/test")
                .await
                .unwrap_err()
                .contains("stat")
        );
        store
            .save_local("media/1/test", b"encrypted bytes")
            .await
            .unwrap();
        assert_eq!(store.verify_object("media/1/test").await.unwrap(), 15);
        assert_eq!(
            store.read_local("media/1/test").await.unwrap().unwrap(),
            b"encrypted bytes"
        );
        store.delete_object("media/1/test").await.unwrap();
        assert!(store.read_local("media/1/test").await.unwrap().is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
