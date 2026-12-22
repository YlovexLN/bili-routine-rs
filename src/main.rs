//! 入口：读取配置 → 初始化存储/加密/HTTP 客户端 → 启动调度与 Web 服务。
//!
//! 启动失败时只打印明确、可复制的修复提示，不回显任何密钥值。

use std::sync::Arc;

use anyhow::Context;
use bili_routine_rs::bilibili::BiliClient;
use bili_routine_rs::crypto::CryptoKey;
use bili_routine_rs::scheduler::{EventBus, Scheduler};
use bili_routine_rs::store::Store;
use bili_routine_rs::tasks::TaskRunner;
use bili_routine_rs::web::{self, AppState};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

/// 启动阶段日志初始化。未设置 RUST_LOG 时给一个安静但可用的默认值。
fn init_tracing() {
    let filter = EnvFilter::try_from_default_env()
        .or_else(|_| EnvFilter::try_new("info,tower_http=warn,hyper=warn,sqlx=warn"))
        .unwrap_or_else(|_| EnvFilter::new("info"));
    let ansi = std::env::var("NO_COLOR").is_err();
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(ansi)
        .with_target(false)
        .init();
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // 容器健康检查：distroless 镜像里没有 curl/wget，用二进制自身探活。
    if std::env::args().any(|a| a == "--healthcheck") {
        let code = healthcheck().await;
        std::process::exit(code);
    }

    // .env 是可选便利项：容器里通常直接用环境变量
    let _ = dotenvy::dotenv();
    init_tracing();
    web::api::health::mark_started();

    let settings = match bili_routine_rs::Settings::load() {
        Ok(settings) => settings,
        Err(err) => {
            // 配置缺失是部署时最常见的失败，单独抬高日志级别到 error 并给出修复指引
            tracing::error!(%err, "配置校验失败，拒绝启动");
            eprintln!("启动失败：{err}");
            std::process::exit(2);
        }
    };

    let crypto = Arc::new(CryptoKey::from_hex(&settings.encryption_key_hex)?);
    let store = Arc::new(
        Store::open(&settings.db_path)
            .with_context(|| format!("打开数据库失败：{}", settings.db_path_display()))?,
    );
    let bus = EventBus::default();
    let client = BiliClient::new(
        settings.network.base_url.clone(),
        std::time::Duration::from_secs(20),
    )
    .context("初始化 B 站客户端失败")?
    .with_live_base_url(settings.network.live_base_url.clone())
    .with_manga_base_url(settings.network.manga_base_url.clone())
    .with_passport_base_url(settings.network.passport_base_url.clone());

    let concurrency = settings.schedule.max_concurrency as usize;
    let runner = TaskRunner::new(
        store.clone(),
        client.clone(),
        crypto.clone(),
        bus.clone(),
        concurrency,
    );
    let notifier = bili_routine_rs::notify::Notifier::from_config(&settings.notify)
        .context("初始化推送配置失败")?;
    if let Some(n) = &notifier {
        tracing::info!(channels = ?n.channels(), "已启用运行结果推送");
    }
    let scheduler = Scheduler::new(
        runner,
        store.clone(),
        bus.clone(),
        settings.tz()?,
        concurrency,
        notifier,
    );
    if let Err(err) = scheduler
        .reload(settings.schedule.enabled, &settings.schedule.cron)
        .await
    {
        tracing::warn!(%err, "调度器启动失败，将只能手动运行");
    }

    let state = AppState {
        store,
        crypto,
        client,
        scheduler: scheduler.clone(),
        bus,
        webui_token: Arc::new(
            web::auth::WebuiGuard::new(&settings.web.token)
                .with_api_enabled(settings.web.api_enabled),
        ),
        settings: Arc::new(settings.clone()),
        sessions: Arc::new(web::auth::SessionStore::default()),
        login: Arc::new(web::LoginStateStore::default()),
    };

    tokio::spawn(web::api::accounts::backfill_faces(state.clone()));
    let app = web::router(state);
    let listener = TcpListener::bind(&settings.web.bind)
        .await
        .with_context(|| format!("监听 {} 失败", settings.web.bind))?;
    tracing::info!(
        addr = %settings.web.bind,
        version = bili_routine_rs::VERSION,
        db = %settings.db_path_display(),
        tz = %settings.timezone,
        "bili-routine-rs 已启动"
    );
    if settings.token_required() {
        tracing::info!("WebUI 已启用令牌校验（WEBUI_TOKEN / web.token）");
    } else {
        tracing::warn!("未配置 WEBUI_TOKEN，WebUI 无需登录即可访问（仅建议本机使用）");
    }
    if settings.web.api_enabled {
        tracing::info!("HTTP API 已开启：外部调用需要令牌或登录会话");
    } else if settings.token_required() {
        tracing::info!("HTTP API 未开启：仅 WebUI 登录会话可访问 /api");
    }

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("HTTP 服务异常退出")?;

    scheduler.shutdown().await;
    tracing::info!("已退出");
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("收到退出信号，正在关闭…");
}

/// 容器健康检查：请求本机 `/api/health`，返回进程退出码。
/// 用 `BIND_ADDR`（或默认端口）探活；失败时不打印敏感信息。
async fn healthcheck() -> i32 {
    let addr = std::env::var("BIND_ADDR")
        .unwrap_or_else(|_| format!("0.0.0.0:{}", bili_routine_rs::config::DEFAULT_PORT));
    let port = addr.rsplit(':').next().unwrap_or("8080").to_string();
    let url = format!("http://127.0.0.1:{port}/api/health");
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(3))
        .build()
    {
        Ok(client) => client,
        Err(_) => return 1,
    };
    match client.get(&url).send().await {
        Ok(response) if response.status().is_success() => 0,
        _ => 1,
    }
}
