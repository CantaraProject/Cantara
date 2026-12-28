//! `cantara-server`: reads its configuration from the environment and serves.

use cantara_server::config::Config;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,tower_http=info,sqlx=warn"));
    if std::env::var("CANTARA_LOG_FORMAT").as_deref() == Ok("json") {
        tracing_subscriber::fmt()
            .with_env_filter(filter)
            .json()
            .init();
    } else {
        tracing_subscriber::fmt().with_env_filter(filter).init();
    }

    let config = match Config::from_env() {
        Ok(config) => config,
        Err(error) => {
            tracing::error!("{error}");
            std::process::exit(2);
        }
    };
    let listen = config.listen;
    let state = match cantara_server::prepare(config).await {
        Ok(state) => state,
        Err(error) => {
            tracing::error!("{error}");
            std::process::exit(1);
        }
    };

    cantara_server::gc::run_periodically(state.clone());

    let listener = match tokio::net::TcpListener::bind(listen).await {
        Ok(listener) => listener,
        Err(error) => {
            tracing::error!("cannot listen on {listen}: {error}");
            std::process::exit(1);
        }
    };
    tracing::info!("serving on {listen}");
    let (stopping, stopped) = tokio::sync::oneshot::channel();
    let shutdown = async {
        asked_to_stop().await;
        tracing::info!("stopping");
        let _ = stopping.send(());
    };
    let app =
        cantara_server::app(state).into_make_service_with_connect_info::<std::net::SocketAddr>();
    let serve = axum::serve(listener, app).with_graceful_shutdown(shutdown);
    let out_of_time = async {
        // Never where the server was not asked to stop but could not go on.
        if stopped.await.is_err() {
            std::future::pending::<()>().await;
        }
        tokio::time::sleep(TIME_TO_FINISH).await;
    };
    tokio::select! {
        served = serve => {
            if let Err(error) = served {
                tracing::error!("{error}");
                std::process::exit(1);
            }
        }
        () = out_of_time => tracing::info!("requests still running were cut off"),
    }
}

/// How long requests may still take once the server is to stop. Docker waits
/// ten seconds before it kills.
const TIME_TO_FINISH: std::time::Duration = std::time::Duration::from_secs(8);

/// Until somebody presses Ctrl+C or, as `docker stop` and systemd do, sends
/// SIGTERM. In a container nothing else would answer that: the first process
/// there is not ended by a signal it does not listen for.
async fn asked_to_stop() {
    let interrupted = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut terminated) => {
                tokio::select! {
                    () = interrupted => {}
                    _ = terminated.recv() => {}
                }
            }
            Err(error) => {
                tracing::warn!("SIGTERM is not listened for: {error}");
                interrupted.await;
            }
        }
    }
    #[cfg(not(unix))]
    interrupted.await;
}
