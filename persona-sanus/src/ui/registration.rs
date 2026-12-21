use std::{collections::BTreeMap, rc::Rc};

use dioxus::prelude::*;
use serde_json::{json, Map, Value};

use super::{
    ActionRow, Button, ButtonVariant, Card, ErrorText, FormColumns, FormGrid, HintText, PageHeader,
    TextField,
};
use crate::{api::AccountKind, auth, http::RequestError};

type Field = (&'static str, &'static str, &'static str, &'static str);

const ACCOUNT: &[Field] = &[
    ("name", "Nombre", "text", "name"),
    ("email", "Correo", "email", "email"),
    ("password", "Contraseña", "password", "new-password"),
];
const PATIENT: &[Field] = &[
    ("cedula", "Cédula", "text", "off"),
    ("birth_date", "Fecha de nacimiento", "text", "bday"),
];
const SOLO_DOCTOR: &[Field] = &[
    ("cedula", "Cédula", "text", "off"),
    (
        "medical_license_number",
        "Número de registro profesional",
        "text",
        "off",
    ),
    ("specialty", "Especialidad", "text", "off"),
];
const CLINIC: &[Field] = &[
    (
        "clinic_legal_name",
        "Nombre de la clínica",
        "text",
        "organization",
    ),
    ("clinic_id", "Identificación de la clínica", "text", "off"),
    ("address", "Dirección", "text", "street-address"),
];
const PHONE: &[Field] = &[("phone", "Teléfono", "tel", "tel")];

const ROLES: &[(AccountKind, &str, &str, &str)] = &[
    (
        AccountKind::Patient,
        "patient",
        "Paciente",
        "Quiero acceder al portal del paciente",
    ),
    (
        AccountKind::SoloDoctor,
        "solo_doctor",
        "Médico independiente",
        "Atiendo en mi propio consultorio",
    ),
    (
        AccountKind::Clinic,
        "clinic",
        "Clínica",
        "Quiero registrar y administrar una clínica",
    ),
];

#[component]
pub(crate) fn RegistrationForm(
    onboarding: bool,
    on_back: EventHandler<()>,
    on_registered: EventHandler<Value>,
) -> Element {
    let mut choice = use_signal(|| None::<AccountKind>);
    let mut confirmed = use_signal(|| false);
    let mut values = use_signal(BTreeMap::<&'static str, String>::new);
    let mut errors = use_signal(BTreeMap::<String, String>::new);
    let mut message = use_signal(String::new);
    let mut mounted = use_signal(BTreeMap::<&'static str, Rc<MountedData>>::new);
    let mut focus_field = use_signal(|| None::<&'static str>);
    let mut submitting = use_signal(|| false);

    use_effect(move || {
        if let Some(key) = focus_field() {
            let target = mounted.peek().get(key).cloned();
            focus_field.set(None);
            if let Some(target) = target {
                spawn(async move {
                    let _ = target.set_focus(true).await;
                });
            }
        }
    });

    let selected = choice();
    let role = selected.map(|kind| match kind {
        AccountKind::Patient => (kind, "Datos del paciente", "Crear cuenta", PATIENT),
        AccountKind::SoloDoctor => (kind, "Datos profesionales", "Crear consultorio", SOLO_DOCTOR),
        AccountKind::Clinic => (kind, "Datos de la clínica", "Crear clínica", CLINIC),
    });
    let Some((kind, title, submit_label, details)) = role.filter(|_| confirmed()) else {
        return rsx! {
            div { id: "registration-choice", class: "ui-registration-shell ui-stack",
                PageHeader {
                    title: if onboarding { "Completa tu registro".to_owned() } else { "Crear cuenta".to_owned() },
                    subtitle: None,
                    focus: true,
                }
                Card {
                    form { class: "ui-stack", onsubmit: move |event| {
                        event.prevent_default();
                        if choice().is_some() {
                            confirmed.set(true);
                        }
                    },
                        fieldset { class: "ui-registration-roles",
                            legend { class: "ui-field-label", "Tipo de cuenta" }
                            for &(kind, value, label, description) in ROLES {
                                label { key: "{value}", class: "ui-registration-role",
                                    input {
                                        r#type: "radio",
                                        name: "kind",
                                        value,
                                        checked: selected == Some(kind),
                                        aria_labelledby: "registration-role-{value}",
                                        aria_describedby: "registration-role-note-{value}",
                                        onchange: move |_| choice.set(Some(kind)),
                                    }
                                    span {
                                        span { id: "registration-role-{value}", class: "ui-field-label", "{label}" }
                                        span { id: "registration-role-note-{value}", class: "ui-registration-role-note", "{description}" }
                                    }
                                }
                            }
                        }
                        if let Some((kind, _, _, details)) = role {
                            div {
                                p { class: "ui-field-label", "Ten a mano estos datos obligatorios:" }
                                ul { class: "ui-registration-checklist",
                                    if !onboarding {
                                        if kind == AccountKind::Clinic {
                                            li { "Nombre del administrador, correo y contraseña" }
                                        } else {
                                            li { "Nombre, correo y contraseña" }
                                        }
                                    }
                                    for &(_, label, _, _) in details.iter().chain(PHONE) {
                                        li { "{label}" }
                                    }
                                }
                            }
                        }
                        ActionRow {
                            Button { button_type: "submit".to_owned(), disabled: selected.is_none(), "Continuar" }
                            if !onboarding {
                                Button { variant: ButtonVariant::Secondary, onclick: move |_| on_back.call(()), "Volver" }
                            }
                        }
                    }
                }
            }
        };
    };

    let account = if onboarding { &[][..] } else { ACCOUNT };
    let fields = move || account.iter().chain(details).chain(PHONE);
    let submit = move |event: FormEvent| {
        event.prevent_default();
        if submitting() {
            return;
        }
        let mut submitted: BTreeMap<_, _> = event.values().into_iter().collect();
        let mut body = Map::new();
        body.insert("kind".to_owned(), json!(kind));
        {
            let mut retained = values.write();
            for &(key, _, _, _) in fields() {
                let Some(dioxus::html::FormValue::Text(value)) = submitted.remove(key) else {
                    continue;
                };
                if retained.get(key) != Some(&value) {
                    retained.insert(key, value.clone());
                }
                let value = if key == "password" {
                    value
                } else {
                    let trimmed = value.trim();
                    if trimmed.len() == value.len() {
                        value
                    } else {
                        trimmed.to_owned()
                    }
                };
                body.insert(key.to_owned(), Value::String(value));
            }
        }
        errors.write().clear();
        message.write().clear();
        submitting.set(true);
        spawn(async move {
            match auth::register(Value::Object(body), onboarding).await {
                Ok(value) => {
                    values.write().clear();
                    on_registered.call(value);
                }
                Err(RequestError::Fields(next)) => {
                    let first = fields()
                        .find(|field| next.contains_key(field.0))
                        .map(|field| field.0);
                    if first.is_none() {
                        message.set(
                            "No se pudo completar la solicitud. Inténtalo de nuevo.".to_owned(),
                        );
                    }
                    errors.set(next);
                    focus_field.set(first);
                    submitting.set(false);
                }
                Err(error) => {
                    message.set(error.to_string());
                    submitting.set(false);
                }
            }
        });
    };

    rsx! {
        div { id: "registration-form", class: "ui-registration-shell ui-stack",
            PageHeader { title: title.to_owned(), subtitle: None, focus: true }
            Card {
                form { class: "ui-stack", method: "post", novalidate: true, onsubmit: submit,
                    HintText { text: "Estos datos son declarados por ti y no han sido verificados.".to_owned() }
                    FormGrid { columns: FormColumns::One,
                        for &(key, label, input_type, autocomplete) in fields() {
                            TextField {
                                key: "{key}",
                                label: if key == "name" && kind == AccountKind::Clinic { "Nombre del administrador".to_owned() } else { label.to_owned() },
                                input_type: input_type.to_owned(),
                                name: key.to_owned(),
                                hint: (key == "birth_date").then(|| "Formato: AAAA-MM-DD.".to_owned()),
                                autocomplete: autocomplete.to_owned(),
                                spellcheck: false,
                                required: true,
                                disabled: submitting(),
                                value: values.read().get(key).cloned().unwrap_or_default(),
                                error: errors.read().get(key).cloned(),
                                onmounted: move |event: Event<MountedData>| {
                                    mounted.write().insert(key, event.data());
                                },
                                oninput: move |next| {
                                    values.write().insert(key, next);
                                    errors.write().remove(key);
                                },
                            }
                        }
                    }
                    if !message().is_empty() {
                        ErrorText { text: message() }
                    }
                    ActionRow {
                        Button { button_type: "submit".to_owned(), loading: submitting(),
                            if submitting() { "Procesando..." } else { "{submit_label}" }
                        }
                        Button {
                            variant: ButtonVariant::Secondary,
                            disabled: submitting(),
                            onclick: move |_| {
                                values.write().clear();
                                errors.write().clear();
                                message.write().clear();
                                mounted.write().clear();
                                confirmed.set(false);
                            },
                            "Volver"
                        }
                    }
                }
            }
        }
    }
}
