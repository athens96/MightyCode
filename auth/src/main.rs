use axum::{extract::ConnectInfo, Extension};
use hyper::server::conn::http1;
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    server::graceful::GracefulShutdown,
    service::TowerToHyperService,
};
use mighty_code_auth::{
    admin::{Admin, Service},
    api::Accounts,
    config::Listening,
    devices::Devices,
    google::Google,
    passkeys::Passkeys,
    server::App,
    store::Store,
};
use p256::{ecdsa::SigningKey, pkcs8::DecodePrivateKey, SecretKey};
use std::{env, fs, io, path::PathBuf, process::ExitCode, sync::Arc, time::Duration};
use tokio::{net::TcpListener, sync::Semaphore};

type Startup<T> = std::result::Result<T, &'static str>;

fn required(name: &str) -> Startup<String> {
    env::var(name)
        .ok()
        .filter(|value| !value.is_empty())
        .ok_or("WEB_ORIGIN, MC_SIGNING_KEY and MC_DATABASE are required")
}

fn optional_file(name: &str) -> Startup<Option<String>> {
    let Some(path) = env::var_os(name).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    match fs::read_to_string(path) {
        Ok(data) => Ok(Some(data)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err("could not read account service configuration"),
    }
}

fn create(listening: &Listening) -> Startup<(App, bool, usize)> {
    let origin = required("WEB_ORIGIN")?;
    let pem = fs::read_to_string(required("MC_SIGNING_KEY")?)
        .map_err(|_| "could not read MC_SIGNING_KEY")?;
    let key = SigningKey::from_pkcs8_pem(&pem)
        .or_else(|_| SecretKey::from_sec1_pem(&pem).map(SigningKey::from))
        .map_err(|_| "expected a P-256 signing key in PEM format")?;
    let google = optional_file("MC_GOOGLE_CLIENT")?
        .map(|s| Google::new(&s, &origin).map(Arc::new))
        .transpose()
        .map_err(|_| "invalid Google client")?;
    let enabled = google.is_some();
    let addresses = optional_file("MC_ADMINS")?.unwrap_or_default();
    let operators: Vec<_> = addresses
        .lines()
        .map(|l| l.split('#').next().unwrap_or_default().trim())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let count = operators.len();
    let passkeys = Passkeys::new(&origin).map_err(|_| "invalid passkey origin")?;
    let store =
        Store::open(required("MC_DATABASE")?).map_err(|_| "cannot open or migrate MC_DATABASE")?;
    let service = Service {
        started: store.now(),
        release_file: env::var_os("MC_RELEASE_FILE").map(PathBuf::from),
        backups: env::var_os("MC_BACKUPS").map(PathBuf::from),
    };
    let admin = Admin::new(&store, operators, service).map_err(|_| "cannot load admin bindings")?;
    let accounts = Accounts {
        store,
        admin,
        devices: Devices::new(key, &origin),
        google,
        passkeys,
        passkey_signup: env::var("MC_PASSKEY_SIGNUP").as_deref() == Ok("1"),
        pruned: 0,
    };
    let app = App::new(accounts, &origin, listening.trust_proxy)
        .map_err(|_| "set a dedicated HTTPS origin")?;
    Ok((app, enabled, count))
}

#[cfg(unix)]
fn shutdown() -> Startup<impl std::future::Future<Output = ()>> {
    use tokio::signal::unix::{signal, SignalKind};
    // Register before announcing readiness. A service manager can stop us at once.
    let mut terminate = signal(SignalKind::terminate()).map_err(|_| "cannot listen for SIGTERM")?;
    let mut interrupt = signal(SignalKind::interrupt()).map_err(|_| "cannot listen for SIGINT")?;
    Ok(async move {
        tokio::select! {
            _ = terminate.recv() => {},
            _ = interrupt.recv() => {},
        }
    })
}

#[cfg(not(unix))]
fn shutdown() -> Startup<impl std::future::Future<Output = ()>> {
    Ok(async {
        let _ = tokio::signal::ctrl_c().await;
    })
}

async fn serve() -> Startup<()> {
    let listening = Listening::from_env(|name| env::var(name).ok())
        .map_err(|_| "invalid PORT, HOST or proxy settings")?;
    let (app, google, operators) = create(&listening)?;
    let listener = TcpListener::bind((listening.host.as_str(), listening.port))
        .await
        .map_err(|_| "account server failed to bind")?;
    let stop = shutdown()?;
    let mode = if google { "on" } else { "off (no client file)" };
    println!("google sign-in {mode}, {operators} admin(s)");
    let router = app.router();
    let mut http = http1::Builder::new();
    http.timer(TokioTimer::new())
        .header_read_timeout(Duration::from_secs(10))
        .max_buf_size(8192);
    let graceful = GracefulShutdown::new();
    let available = Arc::new(Semaphore::new(256));
    tokio::pin!(stop);
    loop {
        let permit = tokio::select! {
            _=&mut stop=>break,
            slot=available.clone().acquire_owned()=>slot.map_err(|_|"connection pool closed")?,
        };
        let incoming = tokio::select! {
            _=&mut stop=>break,
            pair=listener.accept()=>pair,
        };
        let (socket, peer) = match incoming {
            Ok(pair) => pair,
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            }
        };
        let service = router.clone().layer(Extension(ConnectInfo(peer)));
        let conn = http.serve_connection(TokioIo::new(socket), TowerToHyperService::new(service));
        let tracked = graceful.watch(conn);
        tokio::spawn(async move {
            let _permit = permit;
            let _ = tracked.await;
        });
    }
    drop(listener);
    let drained = tokio::time::timeout(Duration::from_secs(25), graceful.shutdown()).await;
    app.flush()
        .await
        .map_err(|_| "cannot save final activity counters")?;
    drained.map_err(|_| "timed out waiting for active requests")
}

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    if let Some(first) = args.next() {
        if first == "--version" && args.next().is_none() {
            println!("mighty-code-auth {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        eprintln!("usage: mighty-code-auth [--version]");
        return ExitCode::FAILURE;
    }
    #[cfg(unix)]
    rustix::process::umask(rustix::fs::Mode::from_raw_mode(0o077));
    let result = tokio::runtime::Runtime::new()
        .map_err(|_| "cannot start runtime")
        .and_then(|rt| rt.block_on(serve()));
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
