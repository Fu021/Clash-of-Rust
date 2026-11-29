use super::*;
use crate::messages;
use clash_client_core::config::{
    documents::{Failure, Operation},
    overrides::{self, Change, Document},
    source_view::{self, Page, Position, Request, View},
};
use std::io::{Read, Write};

pub(super) async fn source(args: &Args) -> Result<()> {
    let offset = args.number("offset", 0, usize::MAX)?;
    let revision = args.get("revision").map(str::to_owned);
    let runtime = args.get("view") == Some("runtime");
    let operation = if offset != 0 || revision.is_some() {
        Operation::Navigate
    } else if runtime {
        Operation::Runtime
    } else {
        Operation::Original
    };
    let remote = backend::remote(args)
        .await
        .map_err(|error| report_error(args, operation, error))?;
    let meta = remote
        .request(Command::Meta)
        .await
        .map_err(|error| report_error(args, operation, error))?;
    let profile = super::profile(
        &meta,
        args.positional.first().map(String::as_str),
        args.language(),
    )
    .map_err(|error| report_error(args, operation, error))?;
    let page: Page = remote
        .request(Command::SubscriptionSource {
            request: Request {
                profile: profile.id.clone(),
                view: if runtime {
                    View::Runtime
                } else {
                    View::Original
                },
                show_credentials: args.flag("show-secrets"),
                position: Position::From(offset),
                revision,
            },
        })
        .await
        .map_err(|error| report_error(args, operation, error))?;
    if output::writes_json(args) {
        return output::emit(args, serde_json::to_value(page)?);
    }
    if !args.flag("quiet") {
        if runtime {
            eprintln!(
                "{}",
                if page.applied {
                    messages::source_applied(args.language())
                } else {
                    messages::source_preview(args.language())
                }
            );
        }
        if page.end < page.total {
            eprintln!(
                "{}",
                messages::source_next_page(args.language(), page.end, &page.revision)
            );
        }
    }
    std::io::stdout().lock().write_all(page.text.as_bytes())?;
    Ok(())
}

pub(super) async fn global_override(args: &Args) -> Result<()> {
    let remote = backend::remote(args)
        .await
        .map_err(|error| report_error(args, Operation::OpenOverride, error))?;
    let document: Document = remote
        .request(Command::GlobalOverrideDocument)
        .await
        .map_err(|error| report_error(args, Operation::OpenOverride, error))?;
    if args.path == "config override show" {
        let meta: Meta = remote
            .request(Command::Meta)
            .await
            .map_err(|error| report_error(args, Operation::OpenOverride, error))?;
        let masked = source_view::mask_credentials(
            &document.text,
            &meta.settings.secret,
            args.flag("show-secrets"),
            || false,
        )
        .map_err(|error| report_error(args, Operation::OpenOverride, error))?;
        let text = masked
            .as_ref()
            .map(source_view::SourceText::as_str)
            .transpose()?
            .unwrap_or(&document.text);
        if output::writes_json(args) {
            return output::emit(args, json!({"enabled":document.enabled,"text":text}));
        }
        if !args.flag("quiet") {
            eprintln!(
                "{}",
                if document.enabled {
                    messages::override_enabled(args.language())
                } else {
                    messages::override_disabled(args.language())
                }
            );
        }
        std::io::stdout().lock().write_all(text.as_bytes())?;
        return Ok(());
    }
    let check = args.path == "config override check";
    let operation = if check {
        Operation::Check
    } else {
        Operation::Apply
    };
    let text = match args.positional.first().map(String::as_str) {
        Some(path) => read_draft(path, args)
            .await
            .map_err(|error| report_error(args, operation, error))?,
        None => document.text,
    };
    let enabled = args
        .get("state")
        .map(|value| output::on_off(value, args.language()))
        .transpose()?
        .unwrap_or(document.enabled);
    let change = Change {
        text,
        enabled,
        revision: document.revision,
        expected_enabled: document.enabled,
    };
    let command = if check {
        Command::CheckGlobalOverride { change }
    } else {
        Command::SaveGlobalOverride { change }
    };
    let _: Value = remote
        .request(command)
        .await
        .map_err(|error| report_error(args, operation, error))?;
    if check {
        output::emit(args, json!({"valid":true}))
    } else {
        output::emit(args, json!({"saved":true,"enabled":enabled}))
    }
}

async fn read_draft(path: &str, args: &Args) -> Result<String> {
    if path != "-" {
        let path = backend::absolute(path)?;
        return tokio::task::spawn_blocking(move || overrides::read_draft(&path)).await?;
    }
    let (sender, receiver) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("cor-override-input".into())
        .spawn(move || {
            let mut draft = String::new();
            let result = std::io::stdin()
                .take(overrides::EDIT_LIMIT as u64 + 1)
                .read_to_string(&mut draft)
                .map(|_| draft);
            let _ = sender.send(result);
        })?;
    let draft = receiver.await??;
    ensure!(
        draft.len() <= overrides::EDIT_LIMIT,
        "{}",
        messages::override_size_limit(args.language())
    );
    Ok(draft)
}

fn report_error(args: &Args, operation: Operation, error: anyhow::Error) -> anyhow::Error {
    if output::writes_json(args) {
        eprintln!("{}", Failure::new(operation, &error).incident());
    }
    error
}
