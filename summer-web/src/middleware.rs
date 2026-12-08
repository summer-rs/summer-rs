use crate::config::CorsMiddleware;
use crate::config::{
    EnableMiddleware, LimitPayloadMiddleware, Middlewares, StaticAssetsMiddleware,
    TimeoutRequestMiddleware, TraceLoggerMiddleware,
};
use crate::Router;
use anyhow::Context;
use axum::extract::{MatchedPath, Request};
use axum::http::StatusCode;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;
use summer::error::Result;
use tower_http::trace::DefaultOnRequest;
use tower_http::trace::DefaultOnResponse;
use tower_http::{
    catch_panic::CatchPanicLayer,
    compression::CompressionLayer,
    cors::CorsLayer,
    limit::RequestBodyLimitLayer,
    services::{ServeDir, ServeFile},
    timeout::TimeoutLayer,
    trace::TraceLayer,
};
use trace::DefaultOnEos;

pub use tower_http::*;

pub(crate) fn apply_middleware(mut router: Router, middleware: Middlewares) -> Router {
    // Always apply URI capture middleware first (for Problem Details)
    router = router.layer(axum::middleware::from_fn(
        crate::problem_details::capture_request_uri_middleware,
    ));

    if Some(EnableMiddleware { enable: true }) == middleware.catch_panic {
        router = router.layer(CatchPanicLayer::new());
    }
    if Some(EnableMiddleware { enable: true }) == middleware.compression {
        router = router.layer(CompressionLayer::new());
    }
    if let Some(TraceLoggerMiddleware { enable, level }) = middleware.logger {
        if enable {
            let level = level.into();
            router = router.layer(
                TraceLayer::new_for_http()
                    .make_span_with(move |request: &Request| request_span(request, level))
                    .on_request(DefaultOnRequest::default().level(level))
                    .on_response(DefaultOnResponse::default().level(level))
                    .on_eos(DefaultOnEos::default().level(level)),
            );
        }
    }
    if let Some(TimeoutRequestMiddleware { enable, timeout }) = middleware.timeout_request {
        if enable {
            router = router.layer(TimeoutLayer::with_status_code(
                StatusCode::REQUEST_TIMEOUT,
                Duration::from_millis(timeout),
            ));
        }
    }
    if let Some(LimitPayloadMiddleware { enable, body_limit }) = middleware.limit_payload {
        if enable {
            let limit = byte_unit::Byte::from_str(&body_limit)
                .unwrap_or_else(|_| panic!("parse limit payload str failed: {}", body_limit));

            let limit = limit.as_u64() as usize;
            // Override axum's default 2MB body limit for extractors (Multipart, Json, etc.)
            router = router.layer(axum::extract::DefaultBodyLimit::max(limit));
            router = router.layer(RequestBodyLimitLayer::new(limit));
        }
    }
    if let Some(cors) = middleware.cors {
        if cors.enable {
            let cors = build_cors_middleware(&cors).expect("cors middleware build failed");
            router = router.layer(cors);
        }
    }
    if let Some(static_assets) = middleware.static_assets {
        if static_assets.enable {
            router = apply_static_dir(router, static_assets);
        }
    }
    router
}

fn request_span(request: &Request, level: tracing::Level) -> tracing::Span {
    let method = match request.method().as_str() {
        method @ ("GET" | "HEAD" | "POST" | "PUT" | "DELETE" | "CONNECT" | "OPTIONS" | "TRACE"
        | "PATCH") => method,
        _ => "OTHER",
    };
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map_or("<unmatched>", MatchedPath::as_str);

    // Each tracing callsite requires a compile-time level.
    macro_rules! span {
        ($level:expr) => {
            tracing::span!(target: "tower_http::trace::make_span", $level, "request",
                method = %method, route = %route, version = ?request.version())
        };
    }
    match level {
        tracing::Level::ERROR => span!(tracing::Level::ERROR),
        tracing::Level::WARN => span!(tracing::Level::WARN),
        tracing::Level::INFO => span!(tracing::Level::INFO),
        tracing::Level::DEBUG => span!(tracing::Level::DEBUG),
        tracing::Level::TRACE => span!(tracing::Level::TRACE),
    }
}

fn apply_static_dir(router: Router, static_assets: StaticAssetsMiddleware) -> Router {
    if static_assets.must_exist
        && (!PathBuf::from(&static_assets.path).exists()
            || !PathBuf::from(&static_assets.fallback).exists())
    {
        panic!(
            "one of the static path are not found, Folder `{}` fallback: `{}`",
            static_assets.path, static_assets.fallback
        );
    }

    let fallback = ServeFile::new(format!("{}/{}", static_assets.path, static_assets.fallback));
    let serve_dir = ServeDir::new(static_assets.path).not_found_service(fallback);

    let service = if static_assets.precompressed {
        tracing::info!("[Middleware] Enable precompressed static assets");
        serve_dir.precompressed_gzip()
    } else {
        serve_dir
    };

    if static_assets.uri == "/" {
        router.fallback_service(service)
    } else {
        router.nest_service(&static_assets.uri, service)
    }
}

fn build_cors_middleware(cors: &CorsMiddleware) -> Result<CorsLayer> {
    let mut layer = CorsLayer::new();

    if let Some(allow_origins) = &cors.allow_origins {
        if allow_origins.iter().any(|item| item == "*") {
            layer = layer.allow_origin(cors::Any);
        } else {
            let mut origins = Vec::with_capacity(allow_origins.len());
            for origin in allow_origins {
                let origin = origin
                    .parse()
                    .with_context(|| format!("cors origin parse failed:{origin}"))?;
                origins.push(origin);
            }
            layer = layer.allow_origin(origins);
        }
    }

    if let Some(allow_headers) = &cors.allow_headers {
        if allow_headers.iter().any(|item| item == "*") {
            layer = layer.allow_headers(cors::Any);
        } else {
            let mut headers = Vec::with_capacity(allow_headers.len());
            for header in allow_headers {
                let header = header
                    .parse()
                    .with_context(|| format!("http header parse failed:{header}"))?;
                headers.push(header);
            }
            layer = layer.allow_headers(headers);
        }
    }

    if let Some(allow_methods) = &cors.allow_methods {
        if allow_methods.iter().any(|item| item == "*") {
            layer = layer.allow_methods(cors::Any);
        } else {
            let mut methods = Vec::with_capacity(allow_methods.len());
            for method in allow_methods {
                let method = method
                    .parse()
                    .with_context(|| format!("http method parse failed:{method}"))?;
                methods.push(method);
            }
            layer = layer.allow_methods(methods);
        }
    }

    if let Some(max_age) = cors.max_age {
        layer = layer.max_age(Duration::from_secs(max_age));
    }

    Ok(layer)
}

#[cfg(test)]
mod tests {
    use crate::WebConfigurator;
    use axum::body::Bytes;
    use axum::http::{Request, StatusCode};
    use axum::routing::post;
    use summer::plugin::ComponentRegistry;
    use summer::App;
    use tower::ServiceExt;

    #[tokio::test]
    async fn trace_spans_use_registered_routes_and_bounded_methods() {
        use std::collections::BTreeMap;
        use std::sync::{Arc, Mutex};
        use tracing::span::{Attributes, Id};
        use tracing_subscriber::{layer::Context, prelude::*, Layer, Registry};

        type Fields = BTreeMap<String, String>;

        #[derive(Clone, Default)]
        struct RequestSpans(Arc<Mutex<Vec<(tracing::Level, Fields)>>>);

        impl Layer<Registry> for RequestSpans {
            fn on_new_span(&self, attrs: &Attributes<'_>, _: &Id, _: Context<'_, Registry>) {
                if attrs.metadata().name() == "request" {
                    let mut fields = Fields::new();
                    attrs.record(
                        &mut |field: &tracing::field::Field, value: &dyn std::fmt::Debug| {
                            fields.insert(field.name().to_owned(), format!("{value:?}"));
                        },
                    );
                    self.0
                        .lock()
                        .unwrap()
                        .push((*attrs.metadata().level(), fields));
                }
            }
        }

        let spans = RequestSpans::default();
        let subscriber = tracing_subscriber::registry().with(spans.clone());
        let _guard = tracing::subscriber::set_default(subscriber);
        let config = serde_json::from_value(serde_json::json!({
            "logger": { "enable": true, "level": "warn" }
        }))
        .unwrap();
        let router = super::apply_middleware(
            crate::Router::new().route("/items/{id}", post(upload_handler)),
            config,
        );
        for (method, uri, status) in [
            ("POST", "/items/42?view=compact", StatusCode::OK),
            ("CUSTOM", "/missing?view=compact", StatusCode::NOT_FOUND),
        ] {
            let request = Request::builder()
                .method(method)
                .uri(uri)
                .header("x-example", "example-header")
                .body(axum::body::Body::from("example-body"))
                .unwrap();
            assert_eq!(
                router.clone().oneshot(request).await.unwrap().status(),
                status
            );
        }
        let spans = spans.0.lock().unwrap();
        assert_eq!(spans.len(), 2);
        for ((level, fields), (method, route)) in spans
            .iter()
            .zip([("POST", "/items/{id}"), ("OTHER", "<unmatched>")])
        {
            assert_eq!(*level, tracing::Level::WARN);
            let expected = Fields::from([
                ("method".to_owned(), method.to_owned()),
                ("route".to_owned(), route.to_owned()),
                ("version".to_owned(), "HTTP/1.1".to_owned()),
            ]);
            assert_eq!(fields, &expected);
        }
    }

    async fn upload_handler(body: Bytes) -> String {
        format!("Received {} bytes", body.len())
    }

    /// After fix: TOML config `body_limit = "5MB"` allows 3MB upload.
    #[tokio::test]
    async fn test_configured_body_limit_allows_large_upload() {
        let toml_config = r#"
            [web.openapi]
            [web.middlewares]
            limit_payload = { enable = true, body_limit = "5MB" }
        "#;

        let built_app = App::new()
            .use_config_str(toml_config)
            .add_router(crate::Router::new().route("/upload", post(upload_handler)))
            .add_plugin(crate::WebPlugin)
            .build()
            .await
            .expect("Failed to build app");

        let router = built_app.get_component::<crate::Router>().unwrap();

        // 3MB — exceeds axum's default 2MB, within configured 5MB
        let body = "x".repeat(3 * 1024 * 1024);
        let response = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/upload")
                    .body(body)
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
    }

    /// Body exceeding configured limit is rejected.
    #[tokio::test]
    async fn test_configured_body_limit_rejects_oversized() {
        let toml_config = r#"
            [web.openapi]
            [web.middlewares]
            limit_payload = { enable = true, body_limit = "1KB" }
        "#;

        let built_app = App::new()
            .use_config_str(toml_config)
            .add_router(crate::Router::new().route("/upload", post(upload_handler)))
            .add_plugin(crate::WebPlugin)
            .build()
            .await
            .expect("Failed to build app");

        let router = built_app.get_component::<crate::Router>().unwrap();

        // 2KB — exceeds configured 1KB
        let body = "x".repeat(2 * 1024);
        let response = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/upload")
                    .body(body)
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    }

    /// Body within configured limit succeeds.
    #[tokio::test]
    async fn test_configured_body_limit_allows_within_limit() {
        let toml_config = r#"
            [web.openapi]
            [web.middlewares]
            limit_payload = { enable = true, body_limit = "1KB" }
        "#;

        let built_app = App::new()
            .use_config_str(toml_config)
            .add_router(crate::Router::new().route("/upload", post(upload_handler)))
            .add_plugin(crate::WebPlugin)
            .build()
            .await
            .expect("Failed to build app");

        let router = built_app.get_component::<crate::Router>().unwrap();

        let body = "x".repeat(512);
        let response = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/upload")
                    .body(body)
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
    }
}
