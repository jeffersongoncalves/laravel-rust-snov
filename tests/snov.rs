use laravel::Application;
use laravel::config::Env;
use laravel::http::client;
use laravel_rust_snov::{Snov, SnovConfig, SnovError, SnovServiceProvider};
use serde_json::json;

fn config() -> SnovConfig {
    SnovConfig {
        client_id: Some("id".into()),
        client_secret: Some("secret".into()),
        ..SnovConfig::default()
    }
}

fn app() -> Application {
    Application::configure()
        .replace_env(Env::default())
        .create()
}

#[tokio::test]
async fn mints_one_token_and_signs_calls() {
    app()
        .scope(async || {
            let http = client::fake()
                .with(
                    "*/oauth/access_token",
                    json!({ "access_token": "tok", "expires_in": 3600 }),
                )
                .with("*", json!({ "success": true }));
            let snov = Snov::new(config());

            snov.emails().verify(&["ada@example.com"]).await.unwrap();
            snov.prospects()
                .add_to_list("ada@example.com", Some("Ada"), None, Some("7"))
                .await
                .unwrap();

            let sent = http.sent();
            assert_eq!(
                sent.iter()
                    .filter(|r| r.url().ends_with("/oauth/access_token"))
                    .count(),
                1
            );
            let add = sent
                .iter()
                .find(|r| r.url().ends_with("/add-prospect-to-list"))
                .unwrap();
            assert_eq!(add.header("authorization"), Some("Bearer tok"));
            let body: serde_json::Value = add.json().unwrap();
            assert_eq!(
                body,
                json!({ "email": "ada@example.com", "firstName": "Ada", "listId": "7" })
            );
        })
        .await;
}

#[tokio::test]
async fn missing_credentials_and_api_errors() {
    app()
        .scope(async || {
            assert!(matches!(
                Snov::default().lists().all().await,
                Err(SnovError::Config(_))
            ));

            let _http = client::fake().with(
                "*",
                client::response()
                    .status(401)
                    .json(json!({ "error": "invalid_client" })),
            );
            let Err(SnovError::Api { status, message }) = Snov::new(config()).lists().all().await
            else {
                panic!("expected an API error");
            };
            assert_eq!((status, message.as_str()), (401, "invalid_client"));
        })
        .await;
}

#[tokio::test]
async fn provider_registers_the_client() {
    let mut env = Env::default();
    env.set(vec![
        ("SNOV_BASE_URL".into(), "http://snov.test/v1".into()),
        ("SNOV_CLIENT_ID".into(), "id".into()),
        ("SNOV_CLIENT_SECRET".into(), "secret".into()),
    ]);
    let app = Application::configure()
        .replace_env(env)
        .with_providers(|providers| {
            providers.add(SnovServiceProvider);
        })
        .create();
    app.scope(async || {
        let http = client::fake().with("*", json!({ "access_token": "t" }));
        let snov = laravel::container::resolve::<Snov>().await.unwrap();
        let _ = snov.technology().check("example.com").await;
        http.assert_sent(|r| r.url().starts_with("http://snov.test/v1/"));
    })
    .await;
}
