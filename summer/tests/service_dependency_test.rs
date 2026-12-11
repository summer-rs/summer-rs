use summer::app::AppBuilder;
use summer::error::AppError;
use summer::plugin::service::{auto_inject_service, Service};
use summer::plugin::{ComponentRegistry, MutableComponentRegistry};

#[derive(Clone)]
struct Database;

#[derive(Clone, Service)]
struct Repository {
    #[inject(component)]
    database: Database,
}

#[derive(Clone, Service)]
struct BusinessService {
    #[inject(component)]
    repository: Repository,
}

#[derive(Clone, Service)]
struct Controller {
    #[inject(component)]
    service: BusinessService,
}

#[test]
fn installs_the_entire_dependency_chain() {
    let mut app = AppBuilder::default();
    app.add_component(Database);

    auto_inject_service(&mut app).unwrap();

    let controller = app.get_component::<Controller>().unwrap();
    let _: Database = controller.service.repository.database;
    assert!(app.has_component::<Repository>());
    assert!(app.has_component::<BusinessService>());
}

#[test]
fn returns_a_missing_component_error_when_the_chain_cannot_be_resolved() {
    let mut app = AppBuilder::default();

    let error = auto_inject_service(&mut app).unwrap_err();

    assert!(matches!(error, AppError::ComponentNotExist(_)));
    assert!(!app.has_component::<Repository>());
    assert!(!app.has_component::<BusinessService>());
    assert!(!app.has_component::<Controller>());
}
