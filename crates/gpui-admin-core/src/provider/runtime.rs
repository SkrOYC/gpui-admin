//! Dedicated current-thread Tokio runtime support shared by first-party
//! Provider implementations.
//!
//! A Tokio runtime must not be dropped from inside one of its execution
//! threads, and an unbounded runtime shutdown can block process exit behind
//! stalled I/O. [`DedicatedRuntime`] avoids both hazards by creating and
//! dropping a current-thread runtime exclusively on its own named OS thread.
//! Shutdown signals that thread to leave its root `block_on`, drains it with
//! `Runtime::shutdown_timeout` under a bounded deadline, and joins the thread
//! unless shutdown was initiated by that same thread.

use std::fmt;
use std::future::Future;
use std::sync::Mutex;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use tokio::runtime::{Builder as RuntimeBuilder, Handle};
use tokio::sync::oneshot;

/// Default upper bound for draining in-flight tasks during shutdown.
pub const DEFAULT_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

const DEFAULT_THREAD_NAME: &str = "gpui-admin-runtime";

/// Configuration for a [`DedicatedRuntime`].
///
/// The default configuration names the thread `gpui-admin-runtime` and uses
/// [`DEFAULT_SHUTDOWN_TIMEOUT`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DedicatedRuntimeConfig {
    /// Name assigned to the runtime's dedicated OS thread.
    pub thread_name: String,
    /// Bounded wait applied while draining in-flight tasks during shutdown.
    pub shutdown_timeout: Duration,
}

impl Default for DedicatedRuntimeConfig {
    fn default() -> Self {
        Self {
            thread_name: DEFAULT_THREAD_NAME.to_owned(),
            shutdown_timeout: DEFAULT_SHUTDOWN_TIMEOUT,
        }
    }
}

/// A current-thread Tokio runtime running on its own named OS thread.
///
/// The runtime is created and dropped only on that thread. Use [`Self::spawn`]
/// to submit work to the dedicated thread, [`Self::block_on`] to wait for a
/// future from outside the runtime, and [`Self::handle`] when an
/// implementation needs direct access to Tokio's runtime handle.
///
/// Dropping the final reference shuts the runtime down explicitly. Because
/// shutdown joins the OS thread, prefer an explicit [`Self::shutdown`] call
/// where the shutdown point is part of an implementation's lifecycle.
pub struct DedicatedRuntime {
    handle: Handle,
    state: Mutex<RuntimeState>,
}

struct RuntimeState {
    shutdown_tx: Option<oneshot::Sender<()>>,
    join_handle: Option<JoinHandle<()>>,
}

impl DedicatedRuntime {
    /// Starts a runtime with [`DedicatedRuntimeConfig::default`].
    pub fn new() -> Result<Self, std::io::Error> {
        Self::with_config(DedicatedRuntimeConfig::default())
    }

    /// Starts a runtime with the provided thread name and shutdown bound.
    ///
    /// The returned error is either the OS thread spawn failure or the Tokio
    /// runtime initialization failure reported by the runtime thread.
    pub fn with_config(config: DedicatedRuntimeConfig) -> Result<Self, std::io::Error> {
        let DedicatedRuntimeConfig {
            thread_name,
            shutdown_timeout,
        } = config;
        let (init_tx, init_rx) = std::sync::mpsc::sync_channel::<Result<Handle, std::io::Error>>(1);
        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();

        let join_handle = thread::Builder::new().name(thread_name).spawn(move || {
            let runtime = match RuntimeBuilder::new_current_thread().enable_all().build() {
                Ok(rt) => rt,
                Err(err) => {
                    let _ = init_tx.send(Err(err));
                    return;
                }
            };

            let handle = runtime.handle().clone();
            if init_tx.send(Ok(handle)).is_err() {
                runtime.shutdown_timeout(shutdown_timeout);
                return;
            }

            // Park the dedicated thread until shutdown is signaled or the
            // sender is dropped.
            runtime.block_on(async move {
                let _ = shutdown_rx.await;
            });

            // Bounded drain guarantees clean exit without hanging on
            // stalled sockets.
            runtime.shutdown_timeout(shutdown_timeout);
        })?;

        let handle = match init_rx.recv() {
            Ok(Ok(handle)) => handle,
            Ok(Err(err)) => {
                let _ = join_handle.join();
                return Err(err);
            }
            Err(_) => {
                let _ = join_handle.join();
                return Err(std::io::Error::other(
                    "dedicated runtime thread exited before initialization completed",
                ));
            }
        };

        Ok(Self {
            handle,
            state: Mutex::new(RuntimeState {
                shutdown_tx: Some(shutdown_tx),
                join_handle: Some(join_handle),
            }),
        })
    }

    /// Returns Tokio's handle for this runtime.
    ///
    /// The handle can be cloned and moved to other threads. Tasks spawned
    /// through it are driven by this runtime's dedicated OS thread.
    pub fn handle(&self) -> &Handle {
        &self.handle
    }

    /// Spawns a future onto the dedicated runtime thread.
    ///
    /// This is a direct convenience wrapper around [`Handle::spawn`].
    ///
    /// Once shutdown has completed, the runtime no longer drives new tasks:
    /// the spawned future is dropped without being polled and the returned
    /// join handle resolves to a cancelled [`tokio::task::JoinError`].
    pub fn spawn<F>(&self, future: F) -> tokio::task::JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.handle.spawn(future)
    }

    /// Blocks the calling thread until `future` completes.
    ///
    /// This delegates to Tokio's [`Handle::block_on`]. The provided future is
    /// polled on the calling thread, while tasks it spawns onto this runtime
    /// are driven by the dedicated runtime thread. Because that dedicated
    /// thread is itself inside the runtime's root `block_on`, Tokio timer and
    /// I/O resources remain driven while shutdown has not begun. Callers
    /// therefore check [`Self::is_shut_down`] before blocking on work that
    /// uses Tokio timers or I/O: once the runtime has shut down those
    /// resources are gone and futures relying on them panic.
    ///
    /// # Panics
    ///
    /// Panics under the same conditions as Tokio's [`Handle::block_on`], in
    /// particular when called from inside an asynchronous execution context,
    /// and — once the runtime has shut down — when the future relies on
    /// Tokio timer or I/O resources that no longer exist.
    #[track_caller]
    pub fn block_on<F: Future>(&self, future: F) -> F::Output {
        self.handle.block_on(future)
    }

    /// Returns `true` once shutdown has been initiated.
    ///
    /// A `true` value means the shutdown signal has been consumed by
    /// [`Self::shutdown`] or [`Drop`]; in-flight tasks may still be draining
    /// on the runtime thread while a concurrent caller is joining it.
    pub fn is_shut_down(&self) -> bool {
        let guard = match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.shutdown_tx.is_none()
    }

    /// Explicitly shuts down the runtime and waits for its OS thread to exit.
    ///
    /// The first call signals the runtime thread to leave its root `block_on`
    /// and drain in-flight tasks within the configured shutdown timeout, then
    /// joins the thread. Later calls are no-ops. When called on the runtime
    /// thread itself, the join is necessarily skipped so shutdown cannot
    /// deadlock by joining its own thread; in that case the join handle is
    /// left in place so a later external `shutdown` or the final external
    /// [`Drop`] still joins the runtime thread. Only when the final reference
    /// itself is dropped on the runtime thread is the join handle dropped
    /// without joining, which detaches the thread rather than deadlocking.
    pub fn shutdown(&self) {
        let (shutdown_tx, join_handle) = {
            let mut guard = match self.state.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            let shutdown_tx = guard.shutdown_tx.take();
            // Extract the join handle only when the caller can actually join:
            // taking it on the runtime thread and then dropping it would
            // detach the thread, so a later external shutdown or the final
            // external Drop could no longer join it.
            let join_handle = match guard.join_handle.as_ref() {
                Some(handle) if handle.thread().id() != thread::current().id() => {
                    guard.join_handle.take()
                }
                _ => None,
            };
            (shutdown_tx, join_handle)
        };

        if let Some(tx) = shutdown_tx {
            let _ = tx.send(());
        }

        if let Some(join_handle) = join_handle {
            let _ = join_handle.join();
        }
    }
}

impl fmt::Debug for DedicatedRuntime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DedicatedRuntime")
            .field("shut_down", &self.is_shut_down())
            .finish_non_exhaustive()
    }
}

impl Drop for DedicatedRuntime {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, mpsc};
    use std::time::Instant;

    fn test_config(thread_name: &str, shutdown_timeout: Duration) -> DedicatedRuntimeConfig {
        DedicatedRuntimeConfig {
            thread_name: thread_name.to_owned(),
            shutdown_timeout,
        }
    }

    #[test]
    fn default_configuration_uses_two_second_shutdown_bound() {
        let config = DedicatedRuntimeConfig::default();

        assert_eq!(config.thread_name, "gpui-admin-runtime");
        assert_eq!(config.shutdown_timeout, Duration::from_secs(2));
        assert_eq!(DEFAULT_SHUTDOWN_TIMEOUT, Duration::from_secs(2));
    }

    #[test]
    fn spawn_runs_future_to_completion_on_the_named_runtime_thread() {
        let runtime = DedicatedRuntime::with_config(test_config(
            "gpui-admin-runtime-test",
            Duration::from_secs(1),
        ))
        .expect("start runtime");

        let direct = runtime.block_on(async {
            tokio::time::sleep(Duration::from_millis(10)).await;
            42
        });
        assert_eq!(direct, 42);

        let task = runtime.spawn(async {
            tokio::time::sleep(Duration::from_millis(10)).await;
            thread::current().name().map(str::to_owned)
        });
        let thread_name = runtime
            .block_on(task)
            .expect("runtime task completes")
            .expect("runtime thread is named");

        assert_eq!(thread_name, "gpui-admin-runtime-test");
    }

    #[test]
    fn shutdown_drains_within_the_configured_bound() {
        let runtime = DedicatedRuntime::with_config(test_config(
            "gpui-admin-runtime-bound-test",
            Duration::from_millis(100),
        ))
        .expect("start runtime");
        let (blocking_started_tx, blocking_started_rx) = mpsc::channel();

        runtime.spawn(async move {
            tokio::task::spawn_blocking(move || {
                blocking_started_tx
                    .send(())
                    .expect("report blocking task start");
                thread::sleep(Duration::from_millis(500));
            });
        });
        blocking_started_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("blocking task starts");
        assert!(!runtime.is_shut_down());

        let started = Instant::now();
        runtime.shutdown();
        let elapsed = started.elapsed();

        assert!(runtime.is_shut_down());
        assert!(
            elapsed >= Duration::from_millis(50),
            "shutdown did not wait for its bounded drain: {elapsed:?}"
        );
        assert!(
            elapsed < Duration::from_millis(450),
            "shutdown exceeded its bounded drain: {elapsed:?}"
        );
    }

    #[test]
    fn dropping_last_reference_from_another_thread_joins_runtime_thread() {
        let runtime = Arc::new(
            DedicatedRuntime::with_config(test_config(
                "gpui-admin-runtime-drop-test",
                Duration::from_secs(1),
            ))
            .expect("start runtime"),
        );
        let (started_tx, started_rx) = mpsc::channel();
        let (finished_tx, finished_rx) = mpsc::channel();

        runtime.spawn(async move {
            tokio::task::spawn_blocking(move || {
                started_tx.send(()).expect("report blocking task start");
                thread::sleep(Duration::from_millis(150));
                finished_tx
                    .send(())
                    .expect("report blocking task completion");
            });
        });
        started_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("runtime blocking task starts");

        drop(runtime);

        assert!(
            finished_rx.try_recv().is_ok(),
            "drop returned before the runtime thread finished draining its task"
        );
    }

    #[test]
    fn shutdown_from_inside_runtime_thread_skips_self_join() {
        let runtime = Arc::new(
            DedicatedRuntime::with_config(test_config(
                "gpui-admin-runtime-self-shutdown-test",
                Duration::from_secs(1),
            ))
            .expect("start runtime"),
        );
        let in_runtime = Arc::clone(&runtime);
        let (done_tx, done_rx) = mpsc::channel();

        runtime.spawn(async move {
            in_runtime.shutdown();
            done_tx.send(()).expect("report shutdown return");
        });

        done_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("shutdown on the runtime thread returns without self-joining");
        assert!(runtime.is_shut_down());
    }

    #[test]
    fn external_drop_joins_runtime_thread_after_in_runtime_shutdown() {
        let runtime = Arc::new(
            DedicatedRuntime::with_config(test_config(
                "gpui-admin-runtime-external-join-test",
                Duration::from_secs(1),
            ))
            .expect("start runtime"),
        );
        let in_runtime = Arc::clone(&runtime);
        let (shutdown_done_tx, shutdown_done_rx) = mpsc::channel();
        let (task_finished_tx, task_finished_rx) = mpsc::channel();

        runtime.spawn(async move {
            // Initiating shutdown on the runtime thread skips the self-join
            // but must leave the join handle in place for an external join.
            in_runtime.shutdown();
            drop(in_runtime);
            shutdown_done_tx
                .send(())
                .expect("report in-runtime shutdown return");
            // Keep the runtime thread busy past the shutdown signal: the
            // bounded drain waits for in-flight blocking tasks, so the
            // runtime thread can only exit once this one has finished.
            tokio::task::spawn_blocking(move || {
                thread::sleep(Duration::from_millis(150));
                task_finished_tx
                    .send(())
                    .expect("report runtime task completion");
            });
        });

        shutdown_done_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("in-runtime shutdown returns");

        // The task has released its reference, so this is the final Arc:
        // dropping it externally must still join the runtime thread even
        // though shutdown was initiated from inside the runtime thread.
        drop(runtime);

        assert!(
            task_finished_rx.try_recv().is_ok(),
            "final drop returned before the runtime thread finished draining its task"
        );
    }

    #[test]
    fn dropping_last_reference_inside_runtime_thread_skips_self_join() {
        let runtime = Arc::new(
            DedicatedRuntime::with_config(test_config(
                "gpui-admin-runtime-self-drop-test",
                Duration::from_secs(1),
            ))
            .expect("start runtime"),
        );
        let tokio_handle = runtime.handle().clone();
        let in_runtime = Arc::clone(&runtime);
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = oneshot::channel::<()>();
        let (done_tx, done_rx) = mpsc::channel();

        tokio_handle.spawn(async move {
            started_tx.send(()).expect("report runtime task start");
            let _ = release_rx.await;
            drop(in_runtime);
            done_tx.send(()).expect("report drop return");
        });
        started_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("runtime task starts");
        drop(runtime);
        release_tx
            .send(())
            .expect("release runtime task after outer reference drops");

        done_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("drop on the runtime thread returns without self-joining");
    }
}
