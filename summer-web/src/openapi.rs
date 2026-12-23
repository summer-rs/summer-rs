use aide::{
    generate::GenContext,
    openapi::{Operation, Parameter, ReferenceOr, Response, StatusCode},
    operation::{parameters_from_schema, ParamLocation},
    Error,
};
use schemars::{json_schema, JsonSchema};

// Re-export Problem Details OpenAPI utilities
#[cfg(feature = "openapi")]
pub use crate::problem_details::{
    problem_details_schema, register_error_response_by_variant, ProblemDetailsVariantInfo,
};

pub fn set_inferred_response(
    ctx: &mut GenContext,
    operation: &mut Operation,
    status: Option<StatusCode>,
    res: Response,
) {
    if operation.responses.is_none() {
        operation.responses = Some(Default::default());
    }

    let responses = operation.responses.as_mut().unwrap();

    match status {
        Some(status_code) => {
            let Some(existing) = responses.responses.get_mut(&status_code) else {
                responses
                    .responses
                    .insert(status_code, ReferenceOr::Item(res));
                return;
            };

            let ReferenceOr::Item(existing_response) = existing else {
                return;
            };

            if existing_response.description != res.description {
                existing_response.description =
                    format!("- {}\n- {}", existing_response.description, res.description);
            }
        }
        None => {
            if responses.default.is_some() {
                ctx.error(Error::InferredDefaultResponseConflict);
            } else {
                responses.default = Some(ReferenceOr::Item(res));
            }
        }
    }
}

/// Document the parameters of a `Path<T>` extractor whose `T` has no parameter names
/// of its own (a single value or a tuple), taking the names from the route path.
///
/// Structs are already documented by aide from their field names.
pub fn set_path_parameters<T: JsonSchema>(
    ctx: &mut GenContext,
    operation: &mut Operation,
    path: &str,
) {
    let schema = ctx.schema.subschema_for::<T>();
    let resolved = ctx.resolve_schema(&schema);
    let schemas = match resolved.get("prefixItems").and_then(|v| v.as_array()) {
        Some(items) => items.clone(),
        None => match resolved.get("type").and_then(|v| v.as_str()) {
            Some("object" | "array" | "null") => return,
            _ => vec![schema.to_value()],
        },
    };

    // `{{` and `}}` are escaped braces, `{*name}` is a wildcard parameter
    let path = path.replace("{{", "").replace("}}", "");
    let names: Vec<&str> = path
        .split('{')
        .filter_map(|part| part.split_once('}'))
        .map(|(name, _)| name.trim_start_matches('*'))
        .collect();

    // axum rejects requests when the counts differ, so there is nothing valid to document
    if names.len() != schemas.len() {
        return;
    }

    for (name, schema) in names.into_iter().zip(schemas) {
        let documented = operation.parameters.iter().any(|param| {
            matches!(param.as_item(), Some(Parameter::Path { parameter_data, .. })
                if parameter_data.name == name)
        });
        if !documented {
            let schema = json_schema!({ "properties": { name: schema }, "required": [name] });
            let params = parameters_from_schema(ctx, schema, ParamLocation::Path);
            operation
                .parameters
                .extend(params.into_iter().map(ReferenceOr::Item));
        }
    }
}
