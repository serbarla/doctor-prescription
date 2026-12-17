use std::future::Future;

use base64::Engine;
use dioxus::prelude::*;
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};

use crate::ui::{Button, ButtonVariant, ErrorText, HintText};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PrintOutcome {
    Cancelled,
    Submitted,
}

#[derive(Clone)]
struct Viewer {
    bytes: std::rc::Rc<Vec<u8>>,
    page: usize,
    count: usize,
    image: std::rc::Rc<String>,
}

fn page_image(bytes: &[u8], index: usize) -> Result<(String, usize), String> {
    let pdf = Pdf::new(bytes.to_vec()).map_err(|_| "No se pudo abrir el PDF.".to_owned())?;
    let pages = pdf.pages();
    let page = pages
        .get(index)
        .ok_or("No se pudo leer la página del PDF.")?;
    let (width, height) = page.render_dimensions();
    if !width.is_finite()
        || !height.is_finite()
        || width <= 0.0
        || height <= 0.0
        || width > 3000.0
        || height > 3000.0
    {
        return Err("El tamaño de la página no es compatible con el visor.".to_owned());
    }
    let image = hayro::render(
        page,
        &RenderCache::new(),
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &PixmapSettings {
            x_scale: 1.5,
            y_scale: 1.5,
            bg_color: WHITE,
        },
    );
    let png = image
        .into_png()
        .map_err(|_| "No se pudo dibujar la página del PDF.")?;
    Ok((
        format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png)
        ),
        pages.len(),
    ))
}

async fn acquire_using<L, R, F>(
    online: bool,
    local: L,
    remote: R,
) -> Result<(Vec<u8>, String), String>
where
    L: FnOnce() -> Result<(Vec<u8>, String), String>,
    R: FnOnce() -> F,
    F: Future<Output = Result<(Vec<u8>, String), crate::http::RequestError>>,
{
    if !online {
        return local();
    }
    match remote().await {
        Ok(document) => Ok(document),
        Err(crate::http::RequestError::Network(_)) => local(),
        Err(error) => Err(error.to_string()),
    }
}

fn cached_pdf(conn: &mut diesel::SqliteConnection, id: &str) -> Result<(Vec<u8>, String), String> {
    let (input, filename) = crate::desktop_local::offline_pdf_action_input(conn, id)?;
    Ok((crate::pdf::render(&input)?, filename))
}

pub(super) async fn acquire(
    id: &str,
    draft: Option<&crate::pdf::PdfInput>,
    online: bool,
) -> Result<(Vec<u8>, String), String> {
    if let Some(input) = draft {
        return Ok((crate::pdf::render(input)?, "Borrador-receta.pdf".to_owned()));
    }
    acquire_using(
        online,
        || {
            #[cfg(test)]
            if let Some(result) = tests::local_override(id) {
                return result;
            }
            cached_pdf(&mut crate::desktop_local::open_local_db()?, id)
        },
        || async {
            #[cfg(test)]
            if let Some(result) = tests::remote_override(id) {
                return result;
            }
            crate::http::prescription_pdf(id).await
        },
    )
    .await
}

#[derive(Clone, Copy)]
enum Action {
    Save,
    Open,
    Print,
}

fn save_with_chooser(
    bytes: &[u8],
    choose: impl FnOnce() -> Option<std::path::PathBuf>,
) -> Result<bool, String> {
    let Some(path) = choose() else {
        return Ok(false);
    };
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|_| {
            "No se pudo crear el PDF. Elige un nombre que no exista y verifica los permisos."
                .to_owned()
        })?;
    if file.write_all(bytes).is_err() {
        drop(file);
        return Err(if std::fs::remove_file(&path).is_ok() {
            "No se pudo guardar el PDF; se retiró el archivo incompleto.".to_owned()
        } else {
            "No se pudo guardar el PDF ni retirar el archivo incompleto del destino elegido."
                .to_owned()
        });
    }
    Ok(true)
}

fn handoff<S, O, P>(
    action: Action,
    bytes: Vec<u8>,
    filename: &str,
    save: S,
    open: O,
    print: P,
) -> Result<&'static str, String>
where
    S: FnOnce(&[u8], &str) -> Result<bool, String>,
    O: FnOnce(Vec<u8>) -> Result<(), String>,
    P: FnOnce(&[u8]) -> Result<PrintOutcome, String>,
{
    match action {
        Action::Save => Ok(if save(&bytes, filename)? {
            "PDF guardado."
        } else {
            "Guardado cancelado."
        }),
        Action::Open => {
            open(bytes)?;
            Ok("PDF abierto en el visor de la aplicación.")
        }
        Action::Print => Ok(match print(&bytes)? {
            PrintOutcome::Cancelled => "Impresión cancelada.",
            PrintOutcome::Submitted => {
                "Trabajo enviado a la impresora. No se ha confirmado la impresión física."
            }
        }),
    }
}

fn native_print(bytes: &[u8]) -> Result<PrintOutcome, String> {
    #[cfg(target_os = "macos")]
    {
        macos::print(bytes)
    }
    #[cfg(target_os = "windows")]
    {
        windows::print(bytes)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = bytes;
        Err("La impresión no está disponible en este sistema.".to_owned())
    }
}

#[component]
pub(crate) fn DesktopPdfActions(
    id: String,
    #[props(default)] draft: Option<crate::pdf::PdfInput>,
) -> Element {
    let sync = use_context::<Signal<crate::ui::SyncStatus>>();
    let mut message = use_signal(String::new);
    let mut hint = use_signal(String::new);
    let mut viewer = use_signal(|| None::<Viewer>);
    let draft = draft.map(std::rc::Rc::new);
    let dispatch = move |action: Action| {
        let id = id.clone();
        let draft = draft.clone();
        let online = sync.peek().online;
        spawn(async move {
            message.set(String::new());
            hint.set(String::new());
            let (bytes, filename) = match acquire(&id, draft.as_deref(), online).await {
                Ok(document) => document,
                Err(error) => {
                    message.set(error);
                    return;
                }
            };
            let result = handoff(
                action,
                bytes,
                &filename,
                |bytes, filename| {
                    #[cfg(test)]
                    if let Some(result) = tests::save_override(bytes, filename) {
                        return result;
                    }
                    save_with_chooser(bytes, || {
                        rfd::FileDialog::new()
                            .add_filter("PDF", &["pdf"])
                            .set_file_name(filename)
                            .save_file()
                    })
                },
                |bytes| {
                    let (image, count) = page_image(&bytes, 0)?;
                    let bytes = std::rc::Rc::new(bytes);
                    let image = std::rc::Rc::new(image);
                    #[cfg(test)]
                    tests::viewer_opened(&bytes, &image);
                    viewer.set(Some(Viewer {
                        bytes,
                        page: 0,
                        count,
                        image,
                    }));
                    Ok(())
                },
                |bytes| {
                    #[cfg(test)]
                    if let Some(result) = tests::print_override(bytes) {
                        return result;
                    }
                    native_print(bytes)
                },
            );
            match result {
                Ok(text) => hint.set(text.to_owned()),
                Err(error) => message.set(error),
            }
        });
    };
    let save = dispatch.clone();
    let open = dispatch.clone();
    rsx! {
        Button { variant: ButtonVariant::Secondary, extra_class: "pdf-action-save".to_owned(), onclick: move |_| save(Action::Save), "Guardar como PDF" }
        Button { variant: ButtonVariant::Secondary, extra_class: "pdf-action-open".to_owned(), onclick: move |_| open(Action::Open), "Abrir PDF" }
        Button { variant: ButtonVariant::Secondary, extra_class: "pdf-action-print".to_owned(), onclick: move |_| dispatch(Action::Print), "Imprimir" }
        HintText { text: "En dispositivos compartidos, protege los archivos y retira las páginas impresas. Selecciona papel A4.".to_owned() }
        if !message().is_empty() { ErrorText { text: message() } }
        if !hint().is_empty() { HintText { text: hint() } }
        if let Some(document) = viewer() {
            section { role: "dialog", aria_label: "Visor de PDF", tabindex: "0",
                p { "Página {document.page + 1} de {document.count}" }
                img { src: "{document.image}", alt: "Página {document.page + 1} de la receta", style: "display: block; max-width: 100%; height: auto;" }
                Button { variant: ButtonVariant::Secondary, disabled: document.page == 0, onclick: move |_| {
                    if let Some(mut current) = viewer() {
                        match page_image(&current.bytes, current.page - 1) { Ok((image, _)) => { current.page -= 1; current.image = image.into(); viewer.set(Some(current)); }, Err(error) => message.set(error) }
                    }
                }, "Página anterior" }
                Button { variant: ButtonVariant::Secondary, disabled: document.page + 1 >= document.count, onclick: move |_| {
                    if let Some(mut current) = viewer() {
                        match page_image(&current.bytes, current.page + 1) { Ok((image, _)) => { current.page += 1; current.image = image.into(); viewer.set(Some(current)); }, Err(error) => message.set(error) }
                    }
                }, "Página siguiente" }
                Button { variant: ButtonVariant::Secondary, extra_class: "pdf-viewer-close".to_owned(), onclick: move |_| viewer.set(None), "Cerrar visor" }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::{Rc, Weak};

    struct Boundary {
        document: Result<(Vec<u8>, String), crate::http::RequestError>,
        online: bool,
        cache: Option<diesel::SqliteConnection>,
        raster: Weak<String>,
        save: Result<bool, String>,
        print: Result<PrintOutcome, String>,
        calls: Vec<String>,
        delivered: Vec<Vec<u8>>,
        viewer: Weak<Vec<u8>>,
    }

    thread_local! {
        static BOUNDARY: RefCell<Option<Rc<RefCell<Boundary>>>> = const { RefCell::new(None) };
        static PAGE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    }

    pub(crate) fn list_fixture() -> Option<Vec<crate::api::Prescription>> {
        PAGE.with(|page| page.get()).map(|_| {
            vec![serde_json::from_value(serde_json::json!({
                "id": "issued-id", "patientId": "patient-id", "patientName": "Synthetic patient",
                "clinicId": "clinic-id", "status": "signed", "clientId": "client-id",
                "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-01T00:00:00Z"
            }))
            .unwrap()]
        })
    }

    pub(crate) fn preview_fixture() -> Option<crate::api::PrescriptionPreview> {
        PAGE.with(|page| page.get())
            .map(|_| crate::api::PrescriptionPreview {
                id: "issued-id".to_owned(),
                status: "signed".to_owned(),
                rx_number: None,
                verification_code: None,
                issued_at: String::new(),
                doc_json: crate::forms::default_document_json(),
                margin_mm: 15,
                variables: Vec::new(),
                medications: Vec::new(),
                qr_data_url: None,
                image_sources: Vec::new(),
            })
    }

    #[derive(Clone, Debug, PartialEq, Routable)]
    enum FixtureRoute {
        #[route("/")]
        PdfFixturePage {},
    }

    #[component]
    fn PdfFixturePage() -> Element {
        if PAGE.with(|page| page.get()).unwrap() {
            rsx! { crate::PrescriptionPreview { id: "issued-id".to_owned() } }
        } else {
            rsx! { crate::Prescriptions { status: None } }
        }
    }

    fn page_test_root() -> Element {
        let user = use_signal(|| {
            Some(crate::auth::SessionUser {
                id: "user-id".to_owned(),
                email: "synthetic@example.test".to_owned(),
                name: "Synthetic".to_owned(),
            })
        });
        let actor = use_signal(|| {
            Some(crate::api::Me {
                practices: Vec::new(),
                profile: crate::api::ProfileSummary {
                    id: "user-id".to_owned(),
                    display_name: "Synthetic".to_owned(),
                    status: "active".to_owned(),
                },
                clinic: None,
                role: Some("secretary".to_owned()),
                doctor: None,
                account_kind: None,
                solo_owner: false,
            })
        });
        let checked = use_signal(|| true);
        let sync = use_signal(|| crate::ui::SyncStatus {
            online: BOUNDARY.with(|slot| slot.borrow().as_ref().unwrap().borrow().online),
            ..Default::default()
        });
        use_context_provider(|| user);
        use_context_provider(|| actor);
        use_context_provider(|| checked);
        use_context_provider(|| sync);
        rsx! { Router::<FixtureRoute> {} }
    }

    pub(super) fn local_override(id: &str) -> Option<Result<(Vec<u8>, String), String>> {
        #[cfg(feature = "server")]
        if let Ok(result) = crate::http::regeneration_tests::CACHE
            .try_with(|cache| cached_pdf(&mut cache.borrow_mut(), id))
        {
            return Some(result);
        }
        BOUNDARY.with(|slot| {
            slot.borrow().as_ref().map(|state| {
                let mut state = state.borrow_mut();
                state.calls.push(format!("local:{id}"));
                cached_pdf(state.cache.as_mut().expect("unexpected cache access"), id)
            })
        })
    }

    pub(super) fn remote_override(
        id: &str,
    ) -> Option<Result<(Vec<u8>, String), crate::http::RequestError>> {
        BOUNDARY.with(|slot| {
            slot.borrow().as_ref().map(|state| {
                let mut state = state.borrow_mut();
                state.calls.push(format!("remote:{id}"));
                state.document.clone()
            })
        })
    }

    pub(super) fn save_override(bytes: &[u8], filename: &str) -> Option<Result<bool, String>> {
        BOUNDARY.with(|slot| {
            slot.borrow().as_ref().map(|state| {
                let mut state = state.borrow_mut();
                state.calls.push(format!("save:{filename}"));
                state.delivered.push(bytes.to_vec());
                state.save.clone()
            })
        })
    }

    pub(super) fn print_override(bytes: &[u8]) -> Option<Result<PrintOutcome, String>> {
        BOUNDARY.with(|slot| {
            slot.borrow().as_ref().map(|state| {
                let mut state = state.borrow_mut();
                state.calls.push("print".to_owned());
                state.delivered.push(bytes.to_vec());
                state.print.clone()
            })
        })
    }

    pub(super) fn viewer_opened(bytes: &Rc<Vec<u8>>, image: &Rc<String>) {
        BOUNDARY.with(|slot| {
            if let Some(state) = slot.borrow().as_ref() {
                state.borrow_mut().viewer = Rc::downgrade(bytes);
                state.borrow_mut().raster = Rc::downgrade(image);
            }
        });
    }

    fn action_test_root() -> Element {
        let sync = use_signal(|| crate::ui::SyncStatus {
            online: true,
            ..Default::default()
        });
        use_context_provider(|| sync);
        rsx! { DesktopPdfActions { id: "issued-id".to_owned() } }
    }

    fn click(dom: &VirtualDom, id: dioxus::core::ElementId) {
        dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
        let data = dioxus::html::PlatformEventData::new(Box::new(
            dioxus::html::SerializedMouseData::default(),
        ));
        dom.runtime().handle_event(
            "click",
            dioxus::core::Event::new(Rc::new(data), true).into_any(),
            id,
        );
    }

    fn button(mutations: &dioxus::core::Mutations, class: &str) -> dioxus::core::ElementId {
        let id = mutations
            .edits
            .iter()
            .find_map(|edit| match edit {
                dioxus::core::Mutation::SetAttribute {
                    name: "class",
                    value: dioxus::core::AttributeValue::Text(value),
                    id,
                    ..
                } if value.split_whitespace().any(|part| part == class) => Some(*id),
                _ => None,
            })
            .unwrap();
        assert!(mutations.edits.iter().any(|edit| matches!(edit,
            dioxus::core::Mutation::NewEventListener { name, id: listener } if name == "click" && *listener == id
        )));
        id
    }

    #[test]
    fn offline_pdf_actions_real_list_and_a4_preview_dispatch_the_same_clicks() {
        use crate::desktop_local::{self, issued_snapshot_tests::*};
        use crate::http::RequestError;
        use diesel::Connection;

        for (preview, online) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut cache = diesel::SqliteConnection::establish(":memory:").unwrap();
            desktop_local::initialize_test_db(&mut cache);
            seed_render_inputs(&mut cache, "actor", "doctor");
            trusted_origin(&mut cache);
            let row = server_issued("issued-id", "doctor", "signed");
            desktop_local::observe_server_draft(&mut cache, &row).unwrap();
            PAGE.with(|page| page.set(Some(preview)));
            let state = Rc::new(RefCell::new(Boundary {
                online,
                cache: Some(cache),
                raster: Weak::new(),
                document: Err(RequestError::Network("disconnected".into())),
                save: Ok(true),
                print: Err("No se pudo imprimir".to_owned()),
                calls: Vec::new(),
                delivered: Vec::new(),
                viewer: Weak::new(),
            }));
            BOUNDARY.with(|slot| *slot.borrow_mut() = Some(state.clone()));
            let mut dom = VirtualDom::new(page_test_root);
            dom.rebuild_to_vec();
            let edits = dom.render_immediate_to_vec();
            assert!(state.borrow().calls.is_empty());
            let save = button(&edits, "pdf-action-save");
            for action in ["pdf-action-save", "pdf-action-print", "pdf-action-open"] {
                click(&dom, button(&edits, action));
                let changes = dom.render_immediate_to_vec();
                let calls = std::mem::take(&mut state.borrow_mut().calls);
                let mut calls = calls.iter().map(String::as_str);
                if online {
                    assert_eq!(calls.next(), Some("remote:issued-id"));
                }
                assert_eq!(calls.next(), Some("local:issued-id"));
                match action {
                    "pdf-action-save" => assert!(calls
                        .next()
                        .unwrap()
                        .starts_with("save:Fixture Patient-receta-01-01-2026")),
                    "pdf-action-print" => {
                        assert_eq!(calls.next(), Some("print"));
                        assert!(format!("{:?}", changes.edits).contains("No se pudo imprimir"));
                    }
                    _ => {
                        let viewer = state.borrow().viewer.upgrade().unwrap();
                        assert!(viewer.starts_with(b"%PDF-"));
                        drop(viewer);
                        assert!(state
                            .borrow()
                            .raster
                            .upgrade()
                            .unwrap()
                            .starts_with("data:image/png;base64,"));
                        click(&dom, button(&changes, "pdf-viewer-close"));
                        let closed = dom.render_immediate_to_vec();
                        assert!(closed.edits.iter().any(|edit| matches!(
                            edit,
                            dioxus::core::Mutation::Remove { .. }
                                | dioxus::core::Mutation::ReplaceWith { .. }
                        )));
                        assert!(state.borrow().viewer.upgrade().is_none());
                        assert!(state.borrow().raster.upgrade().is_none());
                    }
                }
                assert!(calls.next().is_none());
            }
            assert_eq!(state.borrow().delivered.len(), 2);
            for bytes in &state.borrow().delivered {
                let pdf = printpdf::PdfDocument::parse(bytes, &Default::default(), &mut Vec::new())
                    .unwrap();
                let text = pdf.pages[0].extract_text(&pdf.resources).join(" ");
                assert!(text.contains("000100") && text.contains("Fixture medicine"));
            }
            if online {
                state.borrow_mut().document = Err(RequestError::Response("No autorizado".into()));
                click(&dom, save);
                let denied = dom.render_immediate_to_vec();
                assert!(format!("{:?}", denied.edits).contains("No autorizado"));
                assert_eq!(state.borrow().calls, ["remote:issued-id"]);
                assert_eq!(state.borrow().delivered.len(), 2);
            }
            drop(dom);
            BOUNDARY.with(|slot| *slot.borrow_mut() = None);
            PAGE.with(|page| page.set(None));
        }
    }

    #[test]
    fn offline_pdf_actions_buttons_dispatch_only_on_click_and_release_viewer_document() {
        let input = crate::pdf::PdfInput {
            doc_json: crate::forms::default_document_json(),
            values: Vec::new(),
            medications: Vec::new(),
            assets: Vec::new(),
            margin_mm: 15,
            rx_number: None,
            issued_at: None,
            mode: crate::pdf::RenderMode::Draft,
            title: "Synthetic".to_owned(),
        };
        let bytes = crate::pdf::render(&input).unwrap();
        let state = Rc::new(RefCell::new(Boundary {
            document: Ok((bytes.clone(), "issued.pdf".to_owned())),
            online: true,
            cache: None,
            raster: Weak::new(),
            save: Ok(true),
            print: Ok(PrintOutcome::Submitted),
            calls: Vec::new(),
            delivered: Vec::new(),
            viewer: Weak::new(),
        }));
        BOUNDARY.with(|slot| *slot.borrow_mut() = Some(state.clone()));
        let mut dom = VirtualDom::new(action_test_root);
        let edits = dom.rebuild_to_vec();
        let buttons = [
            button(&edits, "pdf-action-save"),
            button(&edits, "pdf-action-open"),
            button(&edits, "pdf-action-print"),
        ];
        dom.render_immediate_to_vec();
        assert!(state.borrow().calls.is_empty());
        click(&dom, buttons[0]);
        dom.render_immediate_to_vec();
        click(&dom, buttons[2]);
        dom.render_immediate_to_vec();
        click(&dom, buttons[1]);
        let viewer_edits = dom.render_immediate_to_vec();
        assert_eq!(
            state.borrow().calls,
            [
                "remote:issued-id",
                "save:issued.pdf",
                "remote:issued-id",
                "print",
                "remote:issued-id"
            ]
        );
        assert_eq!(state.borrow().delivered, [bytes.clone(), bytes.clone()]);
        assert_eq!(state.borrow().viewer.upgrade().as_deref(), Some(&bytes));
        click(&dom, button(&viewer_edits, "pdf-viewer-close"));
        dom.render_immediate_to_vec();
        assert!(state.borrow().viewer.upgrade().is_none());
        BOUNDARY.with(|slot| *slot.borrow_mut() = None);
    }

    #[test]
    fn offline_pdf_actions_buttons_show_boundary_failures_without_further_handoff() {
        let state = Rc::new(RefCell::new(Boundary {
            document: Err(crate::http::RequestError::Response(
                "No autorizado".to_owned(),
            )),
            online: true,
            cache: None,
            raster: Weak::new(),
            save: Err("No se pudo guardar".to_owned()),
            print: Err("No se pudo imprimir".to_owned()),
            calls: Vec::new(),
            delivered: Vec::new(),
            viewer: Weak::new(),
        }));
        BOUNDARY.with(|slot| *slot.borrow_mut() = Some(state.clone()));
        let mut dom = VirtualDom::new(action_test_root);
        let edits = dom.rebuild_to_vec();
        let buttons = [
            button(&edits, "pdf-action-save"),
            button(&edits, "pdf-action-open"),
            button(&edits, "pdf-action-print"),
        ];
        click(&dom, buttons[0]);
        let edits = dom.render_immediate_to_vec();
        assert!(format!("{:?}", edits.edits).contains("No autorizado"));
        assert_eq!(state.borrow().calls, ["remote:issued-id"]);
        state.borrow_mut().document = Ok((b"invalid PDF".to_vec(), "issued.pdf".to_owned()));
        click(&dom, buttons[0]);
        let edits = dom.render_immediate_to_vec();
        assert!(format!("{:?}", edits.edits).contains("No se pudo guardar"));
        click(&dom, buttons[2]);
        let edits = dom.render_immediate_to_vec();
        assert!(format!("{:?}", edits.edits).contains("No se pudo imprimir"));
        click(&dom, buttons[1]);
        let edits = dom.render_immediate_to_vec();
        assert!(format!("{:?}", edits.edits).contains("No se pudo abrir el PDF"));
        assert!(state.borrow().viewer.upgrade().is_none());
        BOUNDARY.with(|slot| *slot.borrow_mut() = None);
    }

    #[test]
    fn offline_pdf_actions_handoff_preserves_bytes_and_reports_outcomes() {
        let delivered = std::cell::RefCell::new(Vec::new());
        let bytes = b"synthetic PDF".to_vec();
        for action in [Action::Save, Action::Open, Action::Print] {
            let result = handoff(
                action,
                bytes.clone(),
                "synthetic.pdf",
                |data, name| {
                    assert_eq!(name, "synthetic.pdf");
                    delivered.borrow_mut().push(data.to_vec());
                    Ok(true)
                },
                |data| {
                    delivered.borrow_mut().push(data);
                    Ok(())
                },
                |data| {
                    delivered.borrow_mut().push(data.to_vec());
                    Ok(PrintOutcome::Submitted)
                },
            )
            .unwrap();
            assert!(!result.is_empty());
        }
        assert_eq!(
            *delivered.borrow(),
            vec![bytes.clone(), bytes.clone(), bytes.clone()]
        );
        let cancelled = handoff(
            Action::Print,
            bytes.clone(),
            "synthetic.pdf",
            |_, _| Ok(false),
            |_| Ok(()),
            |_| Ok(PrintOutcome::Cancelled),
        )
        .unwrap();
        assert_eq!(cancelled, "Impresión cancelada.");
        assert!(handoff(
            Action::Print,
            bytes.clone(),
            "synthetic.pdf",
            |_, _| Ok(false),
            |_| Ok(()),
            |_| Err("Synthetic failure".to_owned())
        )
        .is_err());
        assert!(handoff(
            Action::Open,
            bytes,
            "synthetic.pdf",
            |_, _| Ok(false),
            |_| Err("Synthetic failure".to_owned()),
            |_| Ok(PrintOutcome::Cancelled)
        )
        .is_err());
    }

    #[tokio::test]
    async fn offline_pdf_actions_online_first_prescriptions_issued_pdf_cannot_bypass_server_refusal(
    ) {
        let local = || -> Result<(Vec<u8>, String), String> {
            panic!("authorization refusal must not open the cache")
        };
        let remote = || async {
            Err(crate::http::RequestError::Response(
                "Acceso denegado".to_owned(),
            ))
        };
        assert_eq!(
            acquire_using(true, local, remote).await.unwrap_err(),
            "Acceso denegado"
        );
        let local = || -> Result<(Vec<u8>, String), String> {
            panic!("online regeneration must use the server")
        };
        let remote = || async { Ok((b"server PDF".to_vec(), "server.pdf".to_owned())) };
        assert_eq!(
            acquire_using(true, local, remote).await.unwrap().0,
            b"server PDF"
        );
        let local = || Ok((b"cached PDF".to_vec(), "local.pdf".to_owned()));
        let remote = || async {
            Err(crate::http::RequestError::Network(
                "disconnected".to_owned(),
            ))
        };
        assert_eq!(
            acquire_using(true, local, remote).await.unwrap().0,
            b"cached PDF"
        );
    }

    #[tokio::test]
    async fn offline_pdf_actions_known_offline_does_not_contact_server_on_hit_or_miss() {
        let remote = || async { panic!("known offline actions must not contact the server") };
        let cached = || Ok((b"cached PDF".to_vec(), "local.pdf".to_owned()));
        assert_eq!(
            acquire_using(false, cached, remote).await.unwrap().0,
            b"cached PDF"
        );
        let expired = || Err("Conéctate para consultar esta receta.".to_owned());
        assert_eq!(
            acquire_using(false, expired, remote).await.unwrap_err(),
            "Conéctate para consultar esta receta."
        );
    }

    #[tokio::test]
    async fn offline_pdf_actions_online_first_prescriptions_draft_action_renders_without_issued_cache_or_route(
    ) {
        let input = crate::pdf::PdfInput {
            doc_json: crate::forms::default_document_json(),
            values: Vec::new(),
            medications: Vec::new(),
            assets: Vec::new(),
            margin_mm: 15,
            rx_number: None,
            issued_at: None,
            mode: crate::pdf::RenderMode::Draft,
            title: "Synthetic".to_owned(),
        };
        let (bytes, filename) = acquire("uncached-draft", Some(&input), false)
            .await
            .unwrap();
        assert_eq!(filename, "Borrador-receta.pdf");
        let (image, count) = page_image(&bytes, 0).unwrap();
        assert!(image.starts_with("data:image/png;base64,iVBOR"));
        assert!(count > 0);
        assert!(page_image(&bytes, count).is_err());
        assert!(page_image(b"not a PDF", 0).is_err());
    }

    #[tokio::test]
    async fn offline_pdf_actions_rendered_draft_reaches_each_handoff_without_extra_files() {
        let root = std::env::temp_dir().join(format!("pdf-actions-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let target = root.join("saved.pdf");
        let input = crate::pdf::PdfInput {
            doc_json: crate::forms::default_document_json(),
            values: vec![("patient.name".into(), "Synthetic patient".into())],
            medications: Vec::new(),
            assets: Vec::new(),
            margin_mm: 15,
            rx_number: None,
            issued_at: None,
            mode: crate::pdf::RenderMode::Draft,
            title: "Synthetic".to_owned(),
        };
        let (bytes, filename) = acquire("draft", Some(&input), false).await.unwrap();
        let delivered = std::cell::RefCell::new(Vec::new());
        for action in [Action::Save, Action::Open, Action::Print] {
            handoff(
                action,
                bytes.clone(),
                &filename,
                |data, _| {
                    delivered.borrow_mut().push(data.to_vec());
                    save_with_chooser(data, || Some(target.clone()))
                },
                |data| {
                    let (_, pages) = page_image(&data, 0)?;
                    assert!(pages > 0);
                    delivered.borrow_mut().push(data);
                    Ok(())
                },
                |data| {
                    delivered.borrow_mut().push(data.to_vec());
                    Ok(PrintOutcome::Cancelled)
                },
            )
            .unwrap();
        }
        assert_eq!(
            *delivered.borrow(),
            vec![bytes.clone(), bytes.clone(), bytes.clone()]
        );
        assert_eq!(std::fs::read(&target).unwrap(), bytes);
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        std::fs::remove_file(target).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn offline_pdf_actions_save_cancellation_and_failure_do_not_create_files() {
        let root = std::env::temp_dir().join(format!("pdf-actions-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let target = root.join("saved.pdf");
        assert!(!save_with_chooser(b"%PDF-test", || None).unwrap());
        assert!(!target.exists());
        assert!(save_with_chooser(b"%PDF-test", || Some(
            root.join("missing").join("failed.pdf")
        ))
        .is_err());
        assert!(!root.join("missing").exists());
        assert!(save_with_chooser(b"%PDF-test", || Some(target.clone())).unwrap());
        assert_eq!(std::fs::read(&target).unwrap(), b"%PDF-test");
        assert!(save_with_chooser(b"replacement", || Some(target.clone())).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"%PDF-test");
        std::fs::remove_file(target).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
