use opentelemetry::trace::TracerProvider as _;
use tracing_subscriber::layer::SubscriberExt as _;

const METHODS: [&str; 2] =
    ["garimpo.v1.GarimpoService/Ping", "garimpo.admin.v1.AdminService/SignIn"];
const HEADERS_MAX: usize = 32;
const FRAMES_MAX: usize = 2;

static TRACED: std::sync::LazyLock<opentelemetry_sdk::trace::SdkTracerProvider> =
    std::sync::LazyLock::new(|| {
        let provider = opentelemetry_sdk::trace::SdkTracerProvider::builder().build();
        let layer = tracing_opentelemetry::layer().with_tracer(provider.tracer("fuzz"));
        tracing::subscriber::set_global_default(tracing_subscriber::registry().with(layer))
            .unwrap_or_else(|error| unreachable!("the fuzz target sets the subscriber: {error}"));
        provider
    });

static GRPC_REQUESTS: std::sync::LazyLock<telemetry::Requests> = std::sync::LazyLock::new(|| {
    let meter = opentelemetry::global::meter("fuzz");
    telemetry::Requests::grpc(&meter, METHODS.map(str::to_owned))
});

static HTTP_REQUESTS: std::sync::LazyLock<telemetry::Requests> = std::sync::LazyLock::new(|| {
    let meter = opentelemetry::global::meter("fuzz");
    telemetry::Requests::http(&meter, no_route)
});

#[derive(Debug, arbitrary::Arbitrary)]
enum Header<'bytes> {
    Traceparent(&'bytes [u8]),
    Tracestate(&'bytes [u8]),
    Other(&'bytes [u8], &'bytes [u8]),
}

#[derive(Debug, arbitrary::Arbitrary)]
struct Input<'bytes> {
    grpc: bool,
    method: &'bytes [u8],
    uri: &'bytes [u8],
    headers: Vec<Header<'bytes>>,
    status: u16,
    grpc_status: Option<&'bytes [u8]>,
}

const fn no_route(_: &http::Extensions) -> Option<&str> {
    None
}

pub fn run(data: &[u8]) {
    let Ok(input) = <Input<'_> as arbitrary::Arbitrary>::arbitrary_take_rest(
        arbitrary::Unstructured::new(data),
    ) else {
        return;
    };
    std::sync::LazyLock::force(&TRACED);
    let mut request = http::Request::new(String::new());
    let (Ok(method), Ok(uri)) =
        (http::Method::from_bytes(input.method), http::Uri::try_from(input.uri))
    else {
        return;
    };
    *request.method_mut() = method;
    *request.uri_mut() = uri;
    for header in input.headers.iter().take(HEADERS_MAX) {
        let (name, value) = match header {
            Header::Traceparent(value) => (&b"traceparent"[..], *value),
            Header::Tracestate(value) => (&b"tracestate"[..], *value),
            Header::Other(name, value) => (*name, *value),
        };
        if let (Ok(name), Ok(value)) =
            (http::HeaderName::from_bytes(name), http::HeaderValue::from_bytes(value))
        {
            request.headers_mut().append(name, value);
        }
    }
    let Ok(status) = http::StatusCode::from_u16(input.status) else {
        return;
    };
    let mut response = http::Response::new(String::from("body"));
    *response.status_mut() = status;
    if let Some(grpc_status) = input.grpc_status
        && let Ok(value) = http::HeaderValue::from_bytes(grpc_status)
    {
        response.headers_mut().insert("grpc-status", value);
    }

    let requests = if input.grpc {
        std::sync::LazyLock::force(&GRPC_REQUESTS)
    } else {
        std::sync::LazyLock::force(&HTTP_REQUESTS)
    };
    let inner = tower::service_fn(move |_: http::Request<String>| {
        std::future::ready(Ok::<_, std::convert::Infallible>(response.clone()))
    });
    let mut traced = tower::Layer::layer(requests, inner);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    let future = tower::Service::call(&mut traced, request);
    let std::task::Poll::Ready(Ok(response)) = std::pin::pin!(future).poll(&mut context) else {
        unreachable!("the inner service answers at once");
    };
    assert_eq!(response.status(), status);
    let mut body = std::pin::pin!(response.into_body());
    let mut collected = Vec::new();
    let mut finished = false;
    for _ in 0..FRAMES_MAX {
        match http_body::Body::poll_frame(body.as_mut(), &mut context) {
            std::task::Poll::Ready(Some(Ok(frame))) => {
                if let Ok(bytes) = frame.into_data() {
                    collected.extend_from_slice(&bytes);
                }
            },
            std::task::Poll::Ready(None) => {
                finished = true;
                break;
            },
            std::task::Poll::Ready(Some(Err(error))) => match error {},
            std::task::Poll::Pending => unreachable!("a string's body is ready"),
        }
    }
    assert!(finished, "a string's body ends in at most one frame");
    assert_eq!(collected, b"body");
}

#[cfg(test)]
mod tests {
    fn parse(data: &[u8]) -> super::Input<'_> {
        <super::Input<'_> as arbitrary::Arbitrary>::arbitrary_take_rest(
            arbitrary::Unstructured::new(data),
        )
        .unwrap()
    }

    fn encode_input(
        grpc: bool,
        method: &[u8],
        uri: &[u8],
        status: u16,
        grpc_status: Option<&[u8]>,
    ) -> Vec<u8> {
        let mut front = Vec::new();
        front.push(u8::from(grpc));
        front.extend_from_slice(method);
        front.extend_from_slice(uri);
        front.push(0);
        front.extend_from_slice(&status.to_le_bytes());

        let mut back = Vec::new();
        match grpc_status {
            Some(value) => {
                front.push(1);
                front.extend_from_slice(value);
                back.push(u8::try_from(value.len()).unwrap());
            },
            None => front.push(0),
        }
        back.push(u8::try_from(uri.len()).unwrap());
        back.push(u8::try_from(method.len()).unwrap());

        front.extend_from_slice(&back);
        front
    }

    #[test]
    fn repeated_runs_cover_grpc_and_http_paths() {
        let grpc_known =
            encode_input(true, b"POST", b"/garimpo.v1.GarimpoService/Ping", 200, Some(b"0"));
        assert!(matches!(
            parse(&grpc_known),
            super::Input {
                grpc: true,
                method: b"POST",
                uri: b"/garimpo.v1.GarimpoService/Ping",
                headers,
                status: 200,
                grpc_status: Some(b"0"),
            } if headers.is_empty()
        ));

        let grpc_unknown = encode_input(true, b"POST", b"/other/Method", 200, Some(b"14"));
        assert!(matches!(
            parse(&grpc_unknown),
            super::Input {
                grpc: true,
                method: b"POST",
                uri: b"/other/Method",
                headers,
                status: 200,
                grpc_status: Some(b"14"),
            } if headers.is_empty()
        ));

        let http_known = encode_input(false, b"GET", b"/health", 200, None);
        assert!(matches!(
            parse(&http_known),
            super::Input {
                grpc: false,
                method: b"GET",
                uri: b"/health",
                headers,
                status: 200,
                grpc_status: None,
            } if headers.is_empty()
        ));

        let http_error = encode_input(false, b"BREW", b"/probe", 500, None);
        assert!(matches!(
            parse(&http_error),
            super::Input {
                grpc: false,
                method: b"BREW",
                uri: b"/probe",
                headers,
                status: 500,
                grpc_status: None,
            } if headers.is_empty()
        ));

        let invalid_status = encode_input(false, b"GET", b"/", 0, None);
        assert!(matches!(
            parse(&invalid_status),
            super::Input {
                grpc: false,
                method: b"GET",
                uri: b"/",
                headers,
                status: 0,
                grpc_status: None,
            } if headers.is_empty()
        ));

        for _ in 0..4 {
            super::run(&grpc_known);
            super::run(&grpc_unknown);
            super::run(&http_known);
            super::run(&http_error);
            super::run(&invalid_status);
            super::run(&[]);
        }
    }
}
