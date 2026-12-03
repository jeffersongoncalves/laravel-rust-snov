![Laravel Rust Snov](banners/laravel-rust-snov.png)

# Laravel Rust Snov

[![Release](https://img.shields.io/github/v/release/jeffersongoncalves/laravel-rust-snov?style=flat-square)](https://github.com/jeffersongoncalves/laravel-rust-snov/releases)
[![Tests](https://img.shields.io/github/actions/workflow/status/jeffersongoncalves/laravel-rust-snov/tests.yml?branch=main&label=tests&style=flat-square)](https://github.com/jeffersongoncalves/laravel-rust-snov/actions/workflows/tests.yml)
[![License](https://img.shields.io/github/license/jeffersongoncalves/laravel-rust-snov?style=flat-square)](LICENSE.md)

[Snov.io](https://snov.io) API client for [Laravel for Rust](https://laravel.com/rust): domain search, email finder and verifier, prospects, lists, technology checker and drip campaigns. Built on the framework's HTTP client — `laravel::http::client::fake()` works in your tests.

Rust port of [jeffersongoncalves/laravel-snov](https://github.com/jeffersongoncalves/laravel-snov).

> Laravel for Rust is in beta (0.x). This crate follows it and may break with it until 1.0.

## Installation

```toml
[dependencies]
laravel-rust-snov = { git = "https://github.com/jeffersongoncalves/laravel-rust-snov" }
```

```rust
Application::configure()
    .with_providers(|providers| {
        providers.add(laravel_rust_snov::SnovServiceProvider);
    })
```

## Configuration

| Env | Default |
|---|---|
| `SNOV_CLIENT_ID` | — |
| `SNOV_CLIENT_SECRET` | — |
| `SNOV_BASE_URL` | `https://api.snov.io/v1` |

The OAuth access token is minted on the first call and cached in memory until 60 seconds before it expires.

## Usage

```rust
use laravel::container::Inject;
use laravel_rust_snov::{Snov, SnovError};
use serde_json::json;

async fn leads(snov: Inject<Snov>) -> Result<(), SnovError> {
    snov.domains().search("acme.com", "all", 100, 0).await?;
    snov.domains().count("acme.com").await?;
    snov.emails().find("Ada", "Lovelace", "acme.com").await?;
    snov.emails().verify(&["ada@acme.com"]).await?;
    snov.prospects().find("ada@acme.com").await?;
    snov.prospects().add_to_list("ada@acme.com", Some("Ada"), None, Some("123")).await?;
    snov.lists().all().await?;
    snov.technology().check("acme.com").await?;
    snov.campaigns().add_prospect("42", "ada@acme.com", None, None).await?;

    // Anything else
    snov.post("/get-balance", json!({})).await?;
    Ok(())
}
```

Every call returns `serde_json::Value`. `SnovError` is `Config`, `Api { status, message }` or `Http`.

## Testing

```bash
cargo test
```

## License

The MIT License (MIT). See [LICENSE](LICENSE.md).
