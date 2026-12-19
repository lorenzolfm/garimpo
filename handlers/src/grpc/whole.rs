#![expect(
    clippy::struct_excessive_bools,
    reason = "generated Whole structs mirror proto/garimpo/v1 request messages"
)]

pub(crate) trait Whole: Sized {
    type Whole: Send + 'static;

    fn whole(self) -> Result<Self::Whole, Unset>;
}

pub(crate) struct Unset {
    path: String,
    said: &'static str,
}

impl Unset {
    pub(crate) fn new(path: &str, said: &'static str) -> Self {
        Self { path: path.to_owned(), said }
    }
}

pub(crate) fn required<T>(value: Option<T>, field: &str) -> Result<T, Unset> {
    value.ok_or_else(|| Unset::new(field, "a request sets it"))
}

pub(crate) fn within<T>(whole: Result<T, Unset>, field: &str) -> Result<T, Unset> {
    whole.map_err(|Unset { path, said }| Unset { path: format!("{field}.{path}"), said })
}

pub(crate) fn request<Q: Whole>(
    request: tonic::Request<Q>,
) -> Result<tonic::Request<Q::Whole>, tonic::Status> {
    let (metadata, extensions, message) = request.into_parts();
    let message = message.whole().map_err(|Unset { path, said }| {
        tonic::Status::invalid_argument(format!("{path}: {said}"))
    })?;
    Ok(tonic::Request::from_parts(metadata, extensions, message))
}

pub(crate) struct WholeStream<Q: Whole>(tonic::Streaming<Q>);

impl<Q: Whole> WholeStream<Q> {
    pub(crate) async fn message(&mut self) -> Result<Option<Q::Whole>, tonic::Status> {
        let Some(message) = self.0.message().await? else {
            return Ok(None);
        };
        let whole = message.whole().map_err(|Unset { path, said }| {
            tonic::Status::invalid_argument(format!("{path}: {said}"))
        })?;
        Ok(Some(whole))
    }
}

pub(crate) fn stream_request<Q: Whole>(
    request: tonic::Request<tonic::Streaming<Q>>,
) -> tonic::Request<WholeStream<Q>> {
    let (metadata, extensions, stream) = request.into_parts();
    tonic::Request::from_parts(metadata, extensions, WholeStream(stream))
}

struct Adapted<T>(T);

struct ControlAdapted<T> {
    service: T,
    gate: crate::grpc::admin::ControlGate,
}

include!(concat!(env!("OUT_DIR"), "/whole.rs"));
