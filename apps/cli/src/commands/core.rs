//! List, add, choose and remove mihomo versions.
use super::*;
use clash_client_core::config::CoreEngine;
use clash_client_core::cores::{self, CoreRelease, CoreStatus, MIHOMO, Selection, UpdateOutcome};
use std::io::IsTerminal;

#[derive(serde::Deserialize)]
struct Status {
    status: CoreStatus,
    running: Option<String>,
}

pub(super) async fn execute(args: &Args) -> Result<()> {
    match args.path.as_str() {
        "core list" => {
            let value = list(&backend::request(args, Command::MihomoStatus).await?);
            output::emit(args, value)
        }
        "core available" => {
            let releases: Vec<CoreRelease> =
                backend::request(args, Command::MihomoReleases).await?;
            let Status { status, .. } = backend::request(args, Command::MihomoStatus).await?;
            let bundled = status
                .bundled_version
                .as_deref()
                .and_then(|version| MIHOMO.canonical_tag(version));
            let rows: Vec<_> = releases
                .iter()
                .map(|release| {
                    let source = if status.versions.iter().any(|item| item.tag == release.tag) {
                        json!("downloaded")
                    } else if bundled.as_ref() == Some(&release.tag) {
                        json!("bundled")
                    } else {
                        Value::Null
                    };
                    json!({
                        "version":release.tag,
                        "published_at":release.published_at,
                        "size":release.asset_size,
                        "source":source,
                    })
                })
                .collect();
            output::emit(args, Value::Array(rows))
        }
        "core add" => {
            let version = version(args)?;
            change(
                args,
                Command::MihomoInstall { version },
                Some(Selection::Auto),
            )
            .await
        }
        "core update" => change(args, Command::MihomoUpdate, Some(Selection::Auto)).await,
        "core use" => {
            let version = Selection::parse(&args.positional[0])?;
            change(
                args,
                Command::MihomoSelect {
                    version: version.clone(),
                },
                Some(version),
            )
            .await
        }
        "core remove" => {
            let version = version(args)?;
            change(args, Command::MihomoRemove { version }, None).await
        }
        _ => unreachable!("listed core commands"),
    }
}

fn version(args: &Args) -> Result<String> {
    MIHOMO
        .canonical_tag(&args.positional[0])
        .context("内核版本号无效")
}

fn list(Status { status, running }: &Status) -> Value {
    let selected = status.current_version();
    // TUN can still run the previously authorized version.
    let running_tag = running
        .as_deref()
        .and_then(|version| MIHOMO.canonical_tag(version));
    let active = running_tag.as_deref().or(selected);
    let mut versions: Vec<_> = status
        .versions
        .iter()
        .map(|item| {
            json!({
                "version":item.tag,
                "source":"downloaded",
                "size":item.size,
                "published_at":item.published_at,
                "active":active == Some(item.tag.as_str()),
            })
        })
        .collect();
    if let Some(bundled) = &status.bundled_version {
        let index = status
            .versions
            .iter()
            .position(|item| cores::parse_version(&item.tag) <= cores::parse_version(bundled))
            .unwrap_or(versions.len());
        versions.insert(
            index,
            json!({
                "version":bundled,
                "source":"bundled",
                "size":Value::Null,
                "published_at":Value::Null,
                "active":active == Some(bundled),
            }),
        );
    }
    json!({
        "selection":status.selection,
        "version":selected,
        "running":running,
        "versions":versions,
    })
}

/// Run one change. `selection` is what it leads to when TUN also needs the
/// administrator to approve that core.
async fn change(args: &Args, command: Command, selection: Option<Selection>) -> Result<()> {
    let result: Result<Value> = backend::request(args, command).await;
    let outcome = match (result, selection) {
        (Ok(value), _) => value,
        (Err(error), Some(selection)) if can_authorize_here(&error) => {
            // The background service has no desktop prompt, so ask in this terminal.
            authorize(args, selection.clone()).await?;
            let _: Value =
                backend::request(args, Command::MihomoSelect { version: selection }).await?;
            Value::Null
        }
        (Err(error), _) => return Err(error),
    };
    let status: Status = backend::request(args, Command::MihomoStatus).await?;
    let mut value = list(&status);
    if let Ok(outcome) = serde_json::from_value::<UpdateOutcome>(outcome) {
        let (tag, added) = match outcome {
            UpdateOutcome::UpToDate { version } => (version, false),
            UpdateOutcome::Installed { installed, .. } => (installed.tag, true),
        };
        value["added"] = json!(added.then_some(&tag));
        value["checked"] = json!(tag);
    }
    output::emit(args, value)
}

fn can_authorize_here(error: &anyhow::Error) -> bool {
    cfg!(target_os = "linux")
        && std::io::stdin().is_terminal()
        && format!("{error:#}").contains(clash_client_runtime::platform::NO_AUTHORIZATION_AGENT)
}

async fn authorize(args: &Args, selection: Selection) -> Result<()> {
    let root = backend::data_root(args)?;
    let resources = backend::resources(args)?;
    tokio::task::spawn_blocking(move || {
        clash_client_runtime::engine::cores::CoreChoice::resolve(
            CoreEngine::Mihomo,
            &root,
            &resources,
            &selection,
        )
        .authorize(true)
    })
    .await?
}
