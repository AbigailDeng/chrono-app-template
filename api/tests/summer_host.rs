//! One sequential test owns Summer's global App slot in this test executable.
use std::{sync::Arc, time::Duration};
use summer::{
    app::AppBuilder,
    error::AppError,
    plugin::{ComponentRegistry, MutableComponentRegistry, Plugin},
    App,
};
use tokio::sync::{mpsc, Notify};

#[derive(Debug, PartialEq)]
enum Event {
    Scheduled,
    Started,
    Finished,
    Hook,
}

#[derive(Clone)]
struct Probe {
    events: mpsc::UnboundedSender<Event>,
    stop: Arc<Notify>,
}

impl Probe {
    async fn work(&self) {
        self.events.send(Event::Started).unwrap();
        self.stop.notified().await;
        self.events.send(Event::Finished).unwrap();
    }
}

#[summer::async_trait]
impl Plugin for Probe {
    async fn build(&self, builder: &mut AppBuilder) {
        let dispatch = self.events.clone();
        builder
            .add_component(self.clone())
            .add_scheduler(move |app| {
                // Observe dispatch even if the executor has not polled the future yet.
                dispatch.send(Event::Scheduled).unwrap();
                Box::new(async move {
                    app.try_get_component::<Probe>()?.work().await;
                    Ok("worker returned".into())
                })
            })
            .add_shutdown_hook(|app| {
                Box::new(async move {
                    app.try_get_component::<Probe>()?
                        .events
                        .send(Event::Hook)
                        .unwrap();
                    Ok("shutdown complete".into())
                })
            });
    }
}

#[tokio::test]
async fn build_injects_but_only_run_drives_schedulers_and_hooks() {
    // The timeout bounds a broken implementation. Only events establish progress.
    tokio::time::timeout(Duration::from_secs(5), async {
        let (events, mut received) = mpsc::unbounded_channel();
        let probe = Probe {
            events,
            stop: Arc::new(Notify::new()),
        };
        let empty = App::new().build().await.unwrap();
        assert!(matches!(
            empty.try_get_component::<Probe>(),
            Err(AppError::ComponentNotExist(_))
        ));

        let app = App::new().add_plugin(probe.clone()).build().await.unwrap();
        let worker = app.try_get_component::<Probe>().unwrap();
        assert_eq!(received.try_recv(), Err(mpsc::error::TryRecvError::Empty));

        // The API keeps its own listener. With build(), a caller explicitly
        // drives the task and waits for it without Summer's shutdown hook.
        tokio::join!(worker.work(), async {
            assert_eq!(received.recv().await, Some(Event::Started));
            probe.stop.notify_one();
        });
        assert_eq!(received.try_recv(), Ok(Event::Finished));
        assert_eq!(received.try_recv(), Err(mpsc::error::TryRecvError::Empty));

        // A fresh builder uses the same plugin, without WebPlugin or a
        // second process signal handler. run() owns this task and its hook.
        let mut builder = App::new();
        builder.add_plugin(probe.clone());
        tokio::join!(builder.run(), async {
            assert_eq!(received.recv().await, Some(Event::Scheduled));
            assert_eq!(received.recv().await, Some(Event::Started));
            probe.stop.notify_one();
        });
        assert_eq!(received.try_recv(), Ok(Event::Finished));
        assert_eq!(received.try_recv(), Ok(Event::Hook));
        assert_eq!(received.try_recv(), Err(mpsc::error::TryRecvError::Empty));
    })
    .await
    .expect("Summer lifecycle stalled");
}
