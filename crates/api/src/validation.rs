//! `ValidatedJson<T>`: JSON body + `validator` rules, errors mapped to the 422 envelope.

use std::collections::BTreeMap;

use axum::{
    extract::{FromRequest, Request},
    Json,
};
use serde::de::DeserializeOwned;
use validator::{Validate, ValidationErrors, ValidationErrorsKind};

use crate::error::AppError;

pub struct ValidatedJson<T>(pub T);

impl<S, T> FromRequest<S> for ValidatedJson<T>
where
    S: Send + Sync,
    T: DeserializeOwned + Validate,
{
    type Rejection = AppError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let Json(value) = Json::<T>::from_request(req, state).await.map_err(|e| {
            AppError::ValidationMessage(format!("Body JSON tidak valid: {}", e.body_text()))
        })?;
        value.validate().map_err(into_app_error)?;
        Ok(ValidatedJson(value))
    }
}

pub fn into_app_error(errs: ValidationErrors) -> AppError {
    let mut fields = BTreeMap::new();
    collect(&errs, "", &mut fields);
    AppError::Validation(fields)
}

fn collect(errs: &ValidationErrors, prefix: &str, out: &mut BTreeMap<String, String>) {
    for (field, kind) in errs.errors() {
        let name = if prefix.is_empty() {
            field.to_string()
        } else {
            format!("{prefix}.{field}")
        };
        match kind {
            ValidationErrorsKind::Field(list) => {
                let msg = list
                    .iter()
                    .map(|e| {
                        e.message
                            .as_ref()
                            .map(|m| m.to_string())
                            .unwrap_or_else(|| format!("tidak valid ({})", e.code))
                    })
                    .collect::<Vec<_>>()
                    .join("; ");
                out.insert(name, msg);
            }
            ValidationErrorsKind::Struct(inner) => collect(inner, &name, out),
            ValidationErrorsKind::List(items) => {
                for (i, inner) in items {
                    collect(inner, &format!("{name}[{i}]"), out);
                }
            }
        }
    }
}
