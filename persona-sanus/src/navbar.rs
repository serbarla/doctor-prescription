use dioxus::prelude::*;
use dioxus::router::router;

use crate::ui::{
    Button, ButtonLink, ButtonVariant, LogoLockup, NavLink, PillBadge, SyncStatus,
    SyncStatusIndicator,
};
use crate::{
    api, api::Me, auth, auth::SessionUser, clear_persisted_session, http, probe_sync_status, Route,
};

const OFFLINE: &str = "Conéctate a internet para cambiar de consultorio.";
const FAILED: &str = "No se pudo cambiar de consultorio.";

pub(crate) async fn switch_practice(clinic_id: &str, online: bool) -> Result<Me, &'static str> {
    if !online {
        return Err(OFFLINE);
    }
    api::select_practice(clinic_id)
        .await
        .map_err(|error| match error {
            http::RequestError::Network(_) => OFFLINE,
            _ => FAILED,
        })
}

#[component]
fn PracticeSelector(profile: Me) -> Element {
    let user = use_context::<Signal<Option<SessionUser>>>();
    let mut actor = use_context::<Signal<Option<Me>>>();
    let mut sync = use_context::<Signal<SyncStatus>>();
    let navigator = use_navigator();
    let mut busy = use_signal(|| false);
    let mut message = use_signal(|| "");
    let selected = profile.clinic.as_ref();
    let active = selected
        .map(|clinic| clinic.id.as_str())
        .unwrap_or_default();
    let can_switch =
        profile.practices.len() > 1 || (selected.is_none() && !profile.practices.is_empty());
    let submit = move |id: String, target: Option<std::rc::Rc<MountedData>>| {
        if busy() {
            return;
        }
        busy.set(true);
        message.set("");
        spawn(async move {
            let result = switch_practice(&id, http::is_server_reachable().await).await;
            busy.set(false);
            let Some(session) = user() else { return };
            match result {
                Ok(next) => {
                    http::set_practice(Some(&next));
                    #[cfg(feature = "desktop")]
                    crate::refresh_local_profile(&session, Some(&next));
                    #[cfg(not(feature = "desktop"))]
                    let _ = session;
                    actor.set(Some(next));
                    sync.set(SyncStatus {
                        online: true,
                        pending: crate::local_pending_count(),
                        failed: crate::local_failed_count(),
                    });
                    navigator.replace(Route::Dashboard {});
                    message.set("Consultorio cambiado.");
                    let _ = api::register_current_device().await;
                }
                Err(error) => {
                    message.set(error);
                    if error == OFFLINE {
                        sync.write().online = false;
                    }
                    if let Some(target) = target {
                        let _ = target.set_focus(true).await;
                    }
                }
            }
        });
    };
    rsx! {
        div { class: "ui-practice",
            if let Some(clinic) = selected {
                span { "Consultorio activo: " strong { "{clinic.name}" } }
            } else if profile.practices.is_empty() {
                span { role: "status", "No tienes consultorios activos." }
            }
            if can_switch {
                div { class: "ui-actions", role: "group", aria_label: "Cambiar consultorio",
                    span { "Cambiar consultorio" }
                    for practice in profile.practices.iter().filter(|practice| practice.id != active) {
                        PracticeChoice {
                            key: "{practice.id}",
                            practice: practice.clone(),
                            busy: busy(),
                            onselect: {
                                let mut submit = submit;
                                move |(id, target)| submit(id, target)
                            }
                        }
                    }
                }
            }
            span { role: "status", aria_live: "polite",
                if busy() {
                    "Cargando consultorios..."
                } else if can_switch && !sync().online && message().is_empty() {
                    "{OFFLINE}"
                } else {
                    "{message}"
                }
            }
        }
    }
}

#[component]
fn PracticeChoice(
    practice: api::Practice,
    busy: bool,
    onselect: EventHandler<(String, Option<std::rc::Rc<MountedData>>)>,
) -> Element {
    let mut target = use_signal(|| None);
    rsx! {
        button {
            class: "ui-button ui-button--secondary",
            aria_disabled: "{busy}",
            aria_busy: "{busy}",
            onmounted: move |event| target.set(Some(event.data())),
            onclick: move |_| onselect.call((practice.id.clone(), target())),
            "{practice.name}"
        }
    }
}

#[component]
pub(crate) fn Navbar() -> Element {
    let mut user = use_context::<Signal<Option<SessionUser>>>();
    let mut actor = use_context::<Signal<Option<Me>>>();
    let mut sync = use_context::<Signal<SyncStatus>>();
    let navigator = use_navigator();
    let current = user();
    let profile = actor();
    let status = sync();
    let router = router();
    let active = profile.as_ref().and_then(|me| me.clinic.as_ref());
    let route: Route = router.current();
    let needs_selection =
        current.is_some() && active.is_none() && !matches!(route, Route::AuthPage {});
    let practice_key = match route {
        Route::AuthPage {} => String::new(),
        _ => active.map(|clinic| clinic.id.clone()).unwrap_or_default(),
    };
    use_effect(move || {
        let _route: Route = router.current();
        spawn(async move {
            let current_status = probe_sync_status().await;
            sync.set(current_status);
        });
    });

    rsx! {
        header { id: "navbar", class: "ui-navbar",
            div { class: "ui-navbar-inner",
                div { class: "ui-navbar-brand",
                    LogoLockup {}
                    PillBadge {}
                }
                if active.is_some() {
                    nav { class: "ui-navbar-links",
                        NavLink { to: Route::Dashboard {}, label: "Panel".to_owned() }
                        if profile
                            .as_ref()
                            .is_some_and(|actor| actor.can_read_patients())
                        {
                            NavLink { to: Route::Patients {}, label: "Pacientes".to_owned() }
                        }
                        if profile
                            .as_ref()
                            .is_some_and(|actor| actor.can_read_prescriptions())
                        {
                            NavLink {
                                to: Route::Prescriptions { status: None },
                                label: "Recetas".to_owned(),
                            }
                        }
                        if profile
                            .as_ref()
                            .is_some_and(|actor| actor.can_manage_templates())
                        {
                            NavLink { to: Route::Templates {}, label: "Plantillas".to_owned() }
                        }
                        NavLink { to: Route::Settings {}, label: "Configuración".to_owned() }
                    }
                }
                div { class: "ui-navbar-account",
                    if let Some(session) = current {
                        SyncStatusIndicator { status }
                        if status.pending > 0 {
                            Link {
                                class: "ui-sync-link ui-sync-link--pending",
                                to: Route::Prescriptions { status: Some("pending_sync".to_owned()) },
                                if status.pending == 1 {
                                    "· 1 pendiente"
                                } else {
                                    "· {status.pending} pendientes"
                                }
                            }
                        }
                        if status.failed > 0 {
                            Link {
                                class: "ui-sync-link",
                                to: Route::Prescriptions { status: Some("failed".to_owned()) },
                                "{status.failed} con error"
                            }
                        }
                        span { class: "ui-navbar-user", "{session.email}" }
                        Button {
                            variant: ButtonVariant::Ghost,
                            onclick: move |_| {
                                spawn(async move {
                                    let _ = auth::sign_out().await;
                                    clear_persisted_session();
                                    actor.set(None);
                                    user.set(None);
                                    navigator.push(Route::Home {});
                                });
                            },
                            "Cerrar sesión"
                        }
                    } else {
                        ButtonLink {
                            to: Route::AuthPage {},
                            variant: ButtonVariant::Ghost,
                            active_class: None,
                            "Iniciar sesión"
                        }
                    }
                }
            }
            if let Some(profile) = profile {
                PracticeSelector { profile }
            }
        }
        if needs_selection {
            main { class: "ui-page ui-container",
                h1 { class: "ui-page-title", "Selecciona un consultorio" }
            }
        } else {
            for key in [practice_key] {
                Outlet::<Route> { key: "{key}" }
            }
        }
    }
}
