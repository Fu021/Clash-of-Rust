use crate::engine::Engine;
use clash_client_core::runtime::diagnostics::Task;
use clash_client_core::subscription::schedule::Schedule;
use std::{
    sync::Weak,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::{Mutex, watch};

pub(super) fn start(
    engine: Weak<Mutex<Engine>>,
    mut shutdown: watch::Receiver<bool>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut schedule = Schedule::default();
        let mut tick = tokio::time::interval(Duration::from_secs(30));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = tick.tick() => {},
                _ = shutdown.changed() => break,
            }
            if *shutdown.borrow() {
                break;
            }
            let Some(shared) = engine.upgrade() else {
                break;
            };
            let pending = {
                let mut owner = shared.lock().await;
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();
                match owner.prepare_scheduled_subscription(&mut schedule, now) {
                    Ok(pending) => pending,
                    Err(error) => {
                        let mut task = Task::start("subscription", true);
                        task.stage("prepare");
                        owner.subscription_error("prepare", &error);
                        task.result(&Err::<(), _>(error));
                        None
                    }
                }
            };
            let Some((mut job, pending, port)) = pending else {
                continue;
            };
            let mut disconnected = Some(shutdown.clone());
            let mut task = Task::start("subscription", true);
            task.stage("download");
            let result = task
                .run(job.download(
                    async {
                        let url = reqwest::Url::parse(&pending.profile.source)?;
                        crate::subscription::download(&url, port).await
                    },
                    &mut disconnected,
                ))
                .await;
            if *shutdown.borrow() {
                break;
            }
            let mut owner = shared.lock().await;
            if job.ensure_current(&disconnected).is_err() {
                continue;
            }
            let result = match result {
                Ok((raw, usage)) => {
                    task.stage("apply");
                    let result = owner.update_subscription(&pending, raw, usage).await;
                    if let Err(error) = &result {
                        owner.subscription_error("apply", error);
                    }
                    result
                }
                Err(error) => {
                    match pending.is_current(&owner.settings, &owner.profiles, &owner.store) {
                        Ok(false) => Ok(false),
                        Ok(true) => {
                            owner.subscription_error("download", &error);
                            Err(error)
                        }
                        Err(error) => {
                            task.stage("prepare");
                            owner.subscription_error("prepare", &error);
                            Err(error)
                        }
                    }
                }
            };
            if matches!(result, Ok(false)) {
                task.finish("superseded");
            } else {
                task.result(&result);
            }
        }
    })
}
