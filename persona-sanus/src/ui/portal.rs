use dioxus::prelude::*;

use super::{
    format_date, format_timestamp, ActionRow, Badge, BadgeTone, Button, ButtonLink, ButtonVariant,
    CheckboxField, DetailGrid, DetailItem, EmptyState, ErrorText, HintText, ListRow, LoadingState,
    Notice, NoticeTone, PageHeader, PageShell, PrescriptionStatusBadge, SectionCard, TextField,
};
use crate::api::{self, Me, PortalLink, PortalLinkAction, PortalLinkStatus, PortalPrescriptionSummary};
use crate::http::{self, RequestError};
use crate::Route;

const PAGE_SIZE: u32 = 25;
const CONNECTION_REQUIRED: &str = "Sin conexión. Conéctate al servidor para acceder al portal.";
const PRESCRIPTION_UNAVAILABLE: &str = "Esta receta no está disponible para tu cuenta.";
#[derive(Clone, Copy, Default)]
struct Connectivity {
    reachable: Option<bool>,
    generation: u64,
}

type Connection = Signal<Connectivity>;

fn set_reachable(mut online: Connection, reachable: bool) {
    let previous = *online.peek();
    if previous.reachable != Some(reachable) {
        online.set(Connectivity {
            reachable: Some(reachable),
            generation: previous.generation + if reachable { 0 } else { 1 },
        });
    }
}

fn use_connection() -> Connection {
    let online = use_signal(Connectivity::default);
    #[cfg(target_arch = "wasm32")]
    use_future(move || async move {
        let mut monitor = document::eval(
            "for (;;) {
                const probe = new AbortController();
                const stop = () => probe.abort();
                window.addEventListener('offline', stop, { once: true });
                const timeout = setTimeout(stop, 2000);
                let reachable = false;
                try {
                    reachable = navigator.onLine && (await fetch('/health', {
                        cache: 'no-store', signal: probe.signal
                    })).ok && navigator.onLine;
                } catch {} finally {
                    clearTimeout(timeout);
                    window.removeEventListener('offline', stop);
                }
                dioxus.send(reachable);
                await dioxus.recv();
                await new Promise(resolve => {
                    const events = new AbortController();
                    const wake = () => { clearTimeout(timer); events.abort(); resolve(); };
                    const timer = setTimeout(wake, 2000);
                    for (const event of ['online', 'offline']) {
                        window.addEventListener(event, wake, { signal: events.signal });
                    }
                    if (reachable && !navigator.onLine) wake();
                });
            }",
        );
        while let Ok(value) = monitor.recv::<bool>().await {
            set_reachable(online, value);
            if monitor.send(()).is_err() {
                break;
            }
        }
    });
    #[cfg(feature = "desktop")]
    use_future(move || async move {
        loop {
            set_reachable(online, http::is_server_reachable().await);
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
    });
    online
}

fn observe<T>(online: Connection, result: Result<T, RequestError>) -> Result<T, RequestError> {
    if matches!(&result, Err(RequestError::Network(_))) {
        set_reachable(online, false);
    }
    result
}

#[component]
pub(crate) fn StaffPortalLinks(patient_id: String, patient_name: String, clinic_name: String) -> Element {
    let online = use_connection();
    let connection = online();
    rsx! {
        SectionCard {
            title: "Acceso al portal del paciente".to_owned(),
            description: Some(format!("Ficha de {patient_name} · {clinic_name}")),
            match connection.reachable {
                None => rsx! { LoadingState { label: "Comprobando conexión...".to_owned() } },
                Some(false) => rsx! { HintText { text: CONNECTION_REQUIRED.to_owned() } },
                Some(true) => rsx! { StaffPortalControls { key: "{connection.generation}", patient_id, online } },
            }
        }
    }
}

#[component]
fn StaffPortalControls(patient_id: String, online: Connection) -> Element {
    let mut email = use_signal(String::new);
    let mut verified = use_signal(|| false);
    let mut sending = use_signal(|| false);
    let mut submission = use_signal(|| None::<bool>);
    let list_id = patient_id.clone();
    rsx! {
        form { class: "ui-stack",
            onsubmit: move |event| {
                event.prevent_default();
                if sending() || !verified() || email.read().trim().is_empty() || online.peek().reachable != Some(true) {
                    return;
                }
                let address = email();
                let patient_id = patient_id.clone();
                sending.set(true);
                submission.set(None);
                spawn(async move {
                    let result = observe(online, api::request_record_portal_link(&patient_id, &address, true).await);
                    if result.is_ok() {
                        email.set(String::new());
                        verified.set(false);
                    }
                    submission.set(Some(result.is_ok()));
                    sending.set(false);
                });
            },
            TextField {
                label: "Correo exacto de la cuenta del paciente".to_owned(),
                input_type: "email".to_owned(),
                value: email(),
                required: true,
                disabled: sending(),
                spellcheck: false,
                oninput: move |value| {
                    email.set(value);
                    verified.set(false);
                    submission.set(None);
                },
            }
            CheckboxField {
                label: "Verifiqué por fuera de la aplicación la identidad del paciente y que el correo corresponde a su cuenta.".to_owned(),
                description: Some("La aplicación no verifica la identidad por ti. El paciente debe aceptar el vínculo.".to_owned()),
                checked: verified(),
                disabled: sending(),
                onchange: move |value| verified.set(value),
            }
            ActionRow {
                Button {
                    button_type: "submit".to_owned(),
                    disabled: !verified() || email.read().trim().is_empty(),
                    loading: sending(),
                    "Solicitar acceso"
                }
            }
            match submission() {
                Some(true) => rsx! {
                    div { role: "status", Notice { tone: NoticeTone::Success,
                        "Solicitud recibida. Si el correo corresponde a una cuenta de paciente habilitada, la solicitud aparecerá en su portal para que la revise."
                    } }
                },
                Some(false) => rsx! { ErrorText { text: "No se pudo presentar la solicitud. Revisa el correo y vuelve a intentarlo.".to_owned() } },
                None => rsx! {},
            }
        }
        StaffAcceptedLinks { patient_id: list_id, online }
    }
}

#[component]
fn StaffAcceptedLinks(patient_id: String, online: Connection) -> Element {
    let mut links = use_signal(|| None);
    let revoking = use_signal(|| false);
    let revocation = use_signal(|| None::<bool>);
    let load_id = patient_id.clone();
    use_future(move || {
        let id = load_id.clone();
        async move {
            links.set(Some(observe(online, api::fetch_record_portal_links(&id).await)));
        }
    });
    let revoke = move |link_id: String| {
        if revoking() || online.peek().reachable != Some(true) {
            return;
        }
        let patient_id = patient_id.clone();
        let (mut revoking, mut revocation, mut links) = (revoking, revocation, links);
        revoking.set(true);
        revocation.set(None);
        spawn(async move {
            let result = observe(online, api::revoke_record_portal_link(&patient_id, &link_id).await);
            if result.is_ok() {
                if let Some(Ok(rows)) = links.write().as_mut() {
                    rows.retain(|row| row.id != link_id);
                }
            }
            revocation.set(Some(result.is_ok()));
            revoking.set(false);
        });
    };
    let loaded = links.read();
    rsx! {
        div { class: "ui-stack",
            h3 { "Vínculos aceptados" }
            match revocation() {
                Some(true) => rsx! { div { role: "status", Notice { tone: NoticeTone::Success, "Se revocó el acceso a esta ficha." } } },
                Some(false) => rsx! { ErrorText { text: "No se pudo revocar el vínculo.".to_owned() } },
                None => rsx! {},
            }
            match loaded.as_ref() {
                None => rsx! { LoadingState { label: "Cargando vínculos...".to_owned() } },
                Some(Err(_)) => rsx! { ErrorText { text: "No se pudieron cargar los vínculos.".to_owned() } },
                Some(Ok(rows)) if rows.is_empty() => rsx! {
                    EmptyState { title: "Sin vínculos aceptados".to_owned() }
                },
                Some(Ok(rows)) => rsx! {
                    div { class: "ui-list",
                        for row in rows {
                            ListRow {
                                key: "{row.id}",
                                title: row.clinic_name.clone(),
                                meta: link_dates(row),
                                badge: Some(rsx! { LinkBadge { status: row.status } }),
                                Button {
                                    variant: ButtonVariant::Danger,
                                    disabled: revoking(),
                                    onclick: {
                                        let id = row.id.clone();
                                        let revoke = revoke.clone();
                                        move |_| revoke(id.clone())
                                    },
                                    "Revocar acceso"
                                }
                            }
                        }
                    }
                },
            }
        }
    }
}

fn link_dates(link: &PortalLink) -> Vec<String> {
    let created = format!("Solicitud del {}", format_timestamp(&link.created_at));
    if link.status == PortalLinkStatus::Pending {
        vec![created, format!("Vence el {}", format_timestamp(&link.expires_at))]
    } else {
        vec![created]
    }
}

#[component]
fn LinkBadge(status: PortalLinkStatus) -> Element {
    let (tone, label) = match status {
        PortalLinkStatus::Pending => (BadgeTone::Cream, "Pendiente"),
        PortalLinkStatus::Accepted => (BadgeTone::Mint, "Aceptado"),
        PortalLinkStatus::Revoked => (BadgeTone::Neutral, "Revocado"),
    };
    rsx! { Badge { tone, "{label}" } }
}

#[component]
pub(crate) fn PatientPortal(prescription_id: Option<String>) -> Element {
    let actor = use_context::<Signal<Option<Me>>>();
    let checked = use_context::<Signal<bool>>();
    let online = use_connection();
    let connection = online();
    let profile = actor.read();
    let Some(profile) = profile.as_ref().filter(|me| checked() && me.is_patient()) else {
        return rsx! { PageShell { id: "patient-portal".to_owned(), LoadingState {} } };
    };
    rsx! {
        PageShell { id: "patient-portal".to_owned(),
            div { class: "ui-portal-shell ui-stack",
                PageHeader {
                    title: if prescription_id.is_some() { "Detalle de receta".to_owned() } else { "Portal del paciente".to_owned() },
                    subtitle: None,
                    focus: true,
                    if prescription_id.is_some() {
                        ButtonLink { to: Route::Portal {}, variant: ButtonVariant::Secondary, "Volver al portal" }
                    }
                }
                match connection.reachable {
                    None => rsx! { LoadingState { label: "Comprobando conexión...".to_owned() } },
                    Some(false) => rsx! { div { role: "status", Notice { tone: NoticeTone::Warning, "{CONNECTION_REQUIRED}" } } },
                    Some(true) => match prescription_id {
                        Some(id) => rsx! { PortalDetails { key: "{profile.profile.id}:{id}:{connection.generation}", id, online } },
                        None => rsx! { PortalOverview { key: "{profile.profile.id}:{connection.generation}", online } },
                    },
                }
            }
        }
    }
}

type LinkFeedback = Result<&'static str, &'static str>;

#[component]
fn PortalOverview(online: Connection) -> Element {
    let mut revision = use_signal(|| 0u32);
    let mut feedback = use_signal(|| None::<LinkFeedback>);
    let links = rsx! {
        PatientLinks {
            key: "{revision()}",
            online,
            on_updated: move |result| {
                feedback.set(Some(result));
                revision += 1;
            },
        }
    };
    let prescriptions = rsx! { PortalPrescriptions { key: "{revision()}", online } };
    rsx! {
        SectionCard {
            title: "Vínculos con clínicas".to_owned(),
            description: Some("Solo los vínculos que aceptes te permiten ver recetas. Puedes revocar el acceso en cualquier momento.".to_owned()),
            match feedback() {
                Some(Ok(message)) => rsx! { div { role: "status", Notice { tone: NoticeTone::Success, "{message}" } } },
                Some(Err(message)) => rsx! { ErrorText { text: message.to_owned() } },
                None => rsx! {},
            }
            {links}
        }
        {prescriptions}
        crate::AccountSecurity {}
    }
}

#[component]
fn PatientLinks(online: Connection, on_updated: EventHandler<LinkFeedback>) -> Element {
    let mut links = use_signal(|| None);
    let busy = use_signal(|| false);
    use_future(move || async move {
        links.set(Some(observe(online, api::fetch_portal_links().await)));
    });
    let update = move |id: String, action: PortalLinkAction| {
        if busy() || online.peek().reachable != Some(true) {
            return;
        }
        let mut busy = busy;
        busy.set(true);
        spawn(async move {
            let result = observe(online, api::update_portal_link(&id, action).await);
            if online.peek().reachable != Some(true) {
                return;
            }
            on_updated.call(match result {
                Ok(()) => Ok(match action {
                    PortalLinkAction::Accept => "Aceptaste el vínculo.",
                    PortalLinkAction::Reject => "Rechazaste la solicitud.",
                    PortalLinkAction::Revoke => "Revocaste el vínculo. Ya no tienes acceso a las recetas de esa ficha.",
                }),
                Err(_) => Err("No se pudo actualizar el vínculo. Es posible que ya no esté disponible."),
            });
        });
    };
    let loaded = links.read();
    match loaded.as_ref() {
        None => rsx! { LoadingState { label: "Cargando vínculos...".to_owned() } },
        Some(Err(_)) => rsx! { ErrorText { text: "No se pudieron cargar tus vínculos.".to_owned() } },
        Some(Ok(rows)) if rows.is_empty() => rsx! {
            EmptyState {
                title: "Sin vínculos con clínicas".to_owned(),
                description: "Las solicitudes de acceso aparecerán aquí para que puedas revisarlas.".to_owned(),
            }
        },
        Some(Ok(rows)) => rsx! {
            div { class: "ui-list",
                for row in rows {
                    ListRow {
                        key: "{row.id}",
                        title: row.clinic_name.clone(),
                        meta: link_dates(row),
                        badge: Some(rsx! { LinkBadge { status: row.status } }),
                        match row.status {
                            PortalLinkStatus::Pending => rsx! {
                                Button {
                                    disabled: busy(),
                                    onclick: {
                                        let id = row.id.clone();
                                        move |_| update(id.clone(), PortalLinkAction::Accept)
                                    },
                                    "Aceptar solicitud"
                                }
                                Button {
                                    variant: ButtonVariant::Secondary,
                                    disabled: busy(),
                                    onclick: {
                                        let id = row.id.clone();
                                        move |_| update(id.clone(), PortalLinkAction::Reject)
                                    },
                                    "Rechazar solicitud"
                                }
                            },
                            PortalLinkStatus::Accepted => rsx! {
                                Button {
                                    variant: ButtonVariant::Danger,
                                    disabled: busy(),
                                    onclick: {
                                        let id = row.id.clone();
                                        move |_| update(id.clone(), PortalLinkAction::Revoke)
                                    },
                                    "Revocar vínculo"
                                }
                            },
                            PortalLinkStatus::Revoked => rsx! {},
                        }
                    }
                }
            }
        },
    }
}

#[component]
fn PortalPrescriptions(online: Connection) -> Element {
    let mut offset = use_signal(|| 0u32);
    rsx! {
        SectionCard {
            title: "Mis recetas".to_owned(),
            description: Some("Recetas emitidas de las fichas que has vinculado a tu cuenta.".to_owned()),
            PortalPrescriptionPage {
                key: "{offset()}",
                online,
                offset: offset(),
                on_page: move |value| offset.set(value),
            }
        }
    }
}

#[component]
fn PortalPrescriptionPage(online: Connection, offset: u32, on_page: EventHandler<u32>) -> Element {
    let mut prescriptions = use_signal(|| None);
    use_future(move || async move {
        let result = observe(online, api::fetch_portal_prescriptions(PAGE_SIZE + 1, offset).await);
        prescriptions.set(Some(result));
    });
    let loaded = prescriptions.read();
    let rows = match loaded.as_ref() {
        None => return rsx! { LoadingState { label: "Cargando recetas...".to_owned() } },
        Some(Err(_)) => return rsx! { ErrorText { text: "No se pudieron cargar tus recetas.".to_owned() } },
        Some(Ok(rows)) => rows,
    };
    let has_next = rows.len() > PAGE_SIZE as usize;
    rsx! {
        if rows.is_empty() {
            EmptyState {
                title: "Sin recetas disponibles".to_owned(),
                description: if offset == 0 { "Aquí verás las recetas emitidas de tus vínculos aceptados.".to_owned() } else { "No hay recetas en esta página.".to_owned() },
            }
        } else {
            div { class: "ui-list",
                for row in rows.iter().take(PAGE_SIZE as usize) {
                    ListRow {
                        key: "{row.id}",
                        title: prescription_title(row),
                        meta: vec![row.clinic_name.clone(), optional_issue_date(row)],
                        badge: Some(rsx! { PrescriptionStatusBadge { status: row.status.clone() } }),
                        if http::opaque_segment(&row.id).is_ok() {
                            ButtonLink {
                                to: Route::PortalPrescription { id: row.id.clone() },
                                variant: ButtonVariant::Secondary,
                                "Ver receta"
                            }
                        }
                    }
                }
            }
        }
        if offset > 0 || has_next {
            nav { class: "ui-actions", aria_label: "Páginas de recetas",
                Button {
                    variant: ButtonVariant::Secondary,
                    disabled: offset == 0,
                    onclick: move |_| on_page.call(offset.saturating_sub(PAGE_SIZE)),
                    "Anterior"
                }
                span { "Página {offset / PAGE_SIZE + 1}" }
                Button {
                    variant: ButtonVariant::Secondary,
                    disabled: !has_next,
                    onclick: move |_| on_page.call(offset + PAGE_SIZE),
                    "Siguiente"
                }
            }
        }
    }
}

fn prescription_title(row: &PortalPrescriptionSummary) -> String {
    row.rx_number.map_or_else(|| "Receta".to_owned(), |number| format!("Receta n.º {number}"))
}

fn optional_issue_date(row: &PortalPrescriptionSummary) -> String {
    row.issued_at.as_deref().map_or_else(|| "Fecha no disponible".to_owned(), format_date)
}

#[component]
fn PortalDetails(id: String, online: Connection) -> Element {
    let mut prescription = use_signal(|| None);
    let load_id = id.clone();
    use_future(move || {
        let id = load_id.clone();
        async move {
            prescription.set(Some(observe(online, api::fetch_portal_prescription(&id).await)));
        }
    });
    let loaded = prescription.read();
    let current = match loaded.as_ref() {
        None => return rsx! { LoadingState { label: "Cargando receta...".to_owned() } },
        Some(Err(_)) => return rsx! { ErrorText { text: PRESCRIPTION_UNAVAILABLE.to_owned() } },
        Some(Ok(recipe)) => recipe,
    };
    let summary = &current.summary;
    #[cfg(any(feature = "desktop", target_arch = "wasm32"))]
    let pdf = rsx! { PatientPdf { id, online } };
    #[cfg(not(any(feature = "desktop", target_arch = "wasm32")))]
    let pdf = rsx! {};
    rsx! {
        SectionCard { title: prescription_title(summary), description: Some(summary.clinic_name.clone()),
            PrescriptionStatusBadge { status: summary.status.clone() }
            DetailGrid {
                DetailItem { label: "Fecha de emisión".to_owned(), "{optional_issue_date(summary)}" }
                for (label, value) in [
                    ("Diagnóstico", current.diagnosis.as_deref()),
                    ("Indicaciones", current.instructions.as_deref()),
                    ("Signos de alarma", current.warning_signs.as_deref()),
                ] {
                    if let Some(value) = value.filter(|text| !text.is_empty()) {
                        DetailItem { label: label.to_owned(), wide: true,
                            span { class: "ui-portal-copy", "{value}" }
                        }
                    }
                }
            }
            {pdf}
        }
        SectionCard { title: "Medicamentos".to_owned(), description: None,
            if current.medications.is_empty() {
                EmptyState { title: "No hay medicamentos registrados".to_owned() }
            } else {
                div { class: "ui-stack",
                    for medication in &current.medications {
                        article {
                            h3 { "{medication.name}" }
                            DetailGrid {
                                if let Some(quantity) = medication.quantity_number {
                                    DetailItem { label: "Cantidad en números".to_owned(), "{quantity}" }
                                }
                                for (label, value) in [
                                    ("Dosis", &medication.dose),
                                    ("Vía", &medication.route),
                                    ("Frecuencia", &medication.frequency),
                                    ("Duración", &medication.duration),
                                    ("Cantidad", &medication.quantity),
                                    ("Notas", &medication.notes),
                                ] {
                                    if !value.is_empty() {
                                        DetailItem { label: label.to_owned(),
                                            span { class: "ui-portal-copy", "{value}" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(any(feature = "desktop", target_arch = "wasm32"))]
#[component]
fn PatientPdf(id: String, online: Connection) -> Element {
    let mut busy = use_signal(|| false);
    let mut outcome = use_signal(|| None::<Result<bool, RequestError>>);
    rsx! {
        ActionRow {
            Button {
                variant: ButtonVariant::Secondary,
                loading: busy(),
                onclick: move |_| {
                    if busy() || online.peek().reachable != Some(true) {
                        return;
                    }
                    let id = id.clone();
                    busy.set(true);
                    outcome.set(None);
                    spawn(async move {
                        outcome.set(Some(observe(online, download_pdf(&id, online).await)));
                        busy.set(false);
                    });
                },
                "Descargar PDF"
            }
        }
        match outcome.read().as_ref() {
            Some(Err(error)) => rsx! { ErrorText { text: error.to_string() } },
            Some(Ok(true)) => rsx! { div { role: "status", HintText { text: if cfg!(feature = "desktop") { "Se guardó el PDF.".to_owned() } else { "Se inició la descarga del PDF.".to_owned() } } } },
            _ => rsx! {},
        }
    }
}

#[cfg(feature = "desktop")]
async fn download_pdf(id: &str, online: Connection) -> Result<bool, RequestError> {
    let generation = online.peek().generation;
    let Some(file) = rfd::AsyncFileDialog::new()
        .add_filter("PDF", &["pdf"])
        .set_file_name("receta.pdf")
        .save_file()
        .await
    else {
        return Ok(false);
    };
    if !still_online(online, generation) {
        return Ok(false);
    }
    let bytes = http::portal_pdf(id).await.map_err(|error| match error {
        RequestError::Network(_) => error,
        _ => RequestError::Response(PRESCRIPTION_UNAVAILABLE.to_owned()),
    })?;
    if !still_online(online, generation) {
        return Ok(false);
    }
    file.write(bytes.as_ref()).await.map_err(|_| RequestError::Response("No se pudo guardar el PDF.".to_owned()))?;
    Ok(true)
}

#[cfg(any(feature = "desktop", target_arch = "wasm32"))]
fn still_online(online: Connection, generation: u64) -> bool {
    let connection = online.peek();
    connection.reachable == Some(true) && connection.generation == generation
}

#[cfg(target_arch = "wasm32")]
async fn download_pdf(id: &str, online: Connection) -> Result<bool, RequestError> {
    let generation = online.peek().generation;
    let path = api::portal_pdf_path(id)?;
    let mut download = document::eval(
        "const path = await dioxus.recv();
         let blob;
         try {
            const response = await fetch(path, { cache: 'no-store', redirect: 'error' });
            if (response.ok && response.headers.get('Content-Type')?.startsWith('application/pdf')) {
                blob = await response.blob();
            }
         } catch { dioxus.send('offline'); return false; }
         dioxus.send(blob ? 'ready' : 'denied');
         if (!blob) return false;
         const ready = await Promise.race([
            dioxus.recv(),
            new Promise(resolve => setTimeout(() => resolve(false), 2000)),
         ]);
         if (!ready || !navigator.onLine) return false;
         const url = URL.createObjectURL(blob);
         try {
            const link = document.createElement('a');
            link.href = url;
            link.download = 'receta.pdf';
            link.click();
            return true;
         } finally { setTimeout(() => URL.revokeObjectURL(url), 0); }",
    );
    let refused = || RequestError::Response(PRESCRIPTION_UNAVAILABLE.to_owned());
    download.send(path).map_err(|_| refused())?;
    match download.recv::<String>().await.as_deref() {
        Ok("offline") => Err(RequestError::Network(CONNECTION_REQUIRED.to_owned())),
        Ok("ready") => {
            download.send(still_online(online, generation)).map_err(|_| refused())?;
            download.join::<bool>().await.map_err(|_| refused())
        }
        _ => Err(refused()),
    }
}
