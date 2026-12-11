use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

use summer::app::AppBuilder;
use summer::error::{AppError, Result};
use summer::plugin::service::{auto_inject_service, ServiceRegistrar};
use summer::plugin::{ComponentRegistry, MutableComponentRegistry};

#[derive(Clone)]
struct Attempts {
    calls: Arc<AtomicUsize>,
    recover_on_retry: bool,
}

struct FailingRegistrar;

impl ServiceRegistrar for FailingRegistrar {
    fn install_service(&self, app: &mut AppBuilder) -> Result<()> {
        let attempts = app.get_component::<Attempts>().unwrap();
        let call = attempts.calls.fetch_add(1, Ordering::SeqCst) + 1;
        if attempts.recover_on_retry && call > 1 {
            return Ok(());
        }
        Err(AppError::from_io(
            std::io::ErrorKind::ConnectionRefused,
            &format!("service initialization failed on attempt {call}"),
        ))
    }
}

summer::submit_service!(FailingRegistrar);

#[test]
fn preserves_the_error_from_the_failed_installation_pass() {
    let attempts = Attempts {
        calls: Arc::new(AtomicUsize::new(0)),
        recover_on_retry: false,
    };
    let mut app = AppBuilder::default();
    app.add_component(attempts.clone());

    let error = auto_inject_service(&mut app).unwrap_err();

    assert_eq!(
        error.to_string(),
        "service initialization failed on attempt 1"
    );
    assert!(
        matches!(error, AppError::IOError(ref e) if e.kind() == std::io::ErrorKind::ConnectionRefused)
    );
    assert_eq!(attempts.calls.load(Ordering::SeqCst), 1);
}

#[test]
fn does_not_turn_a_failed_pass_into_success_by_reinvoking_a_registrar() {
    let attempts = Attempts {
        calls: Arc::new(AtomicUsize::new(0)),
        recover_on_retry: true,
    };
    let mut app = AppBuilder::default();
    app.add_component(attempts.clone());

    assert!(auto_inject_service(&mut app).is_err());
    assert_eq!(attempts.calls.load(Ordering::SeqCst), 1);
}
