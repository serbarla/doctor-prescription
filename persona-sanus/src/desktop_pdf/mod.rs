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
    bytes: Vec<u8>,
    page: usize,
    count: usize,
    image: String,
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

async fn acquire(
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
            let mut conn = crate::desktop_local::open_local_db()?;
            let (input, filename) = crate::desktop_local::offline_pdf_action_input(&mut conn, id)?;
            Ok((crate::pdf::render(&input)?, filename))
        },
        || crate::http::prescription_pdf(id),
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
                    save_with_chooser(bytes, || {
                        rfd::FileDialog::new()
                            .add_filter("PDF", &["pdf"])
                            .set_file_name(filename)
                            .save_file()
                    })
                },
                |bytes| {
                    let (image, count) = page_image(&bytes, 0)?;
                    viewer.set(Some(Viewer {
                        bytes,
                        page: 0,
                        count,
                        image,
                    }));
                    Ok(())
                },
                native_print,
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
        Button { variant: ButtonVariant::Secondary, onclick: move |_| save(Action::Save), "Guardar como PDF" }
        Button { variant: ButtonVariant::Secondary, onclick: move |_| open(Action::Open), "Abrir PDF" }
        Button { variant: ButtonVariant::Secondary, onclick: move |_| dispatch(Action::Print), "Imprimir" }
        HintText { text: "En dispositivos compartidos, protege los archivos y retira las páginas impresas. Selecciona papel A4.".to_owned() }
        if !message().is_empty() { ErrorText { text: message() } }
        if !hint().is_empty() { HintText { text: hint() } }
        if let Some(document) = viewer() {
            section { role: "dialog", aria_label: "Visor de PDF", tabindex: "0",
                p { "Página {document.page + 1} de {document.count}" }
                img { src: "{document.image}", alt: "Página {document.page + 1} de la receta", style: "display: block; max-width: 100%; height: auto;" }
                Button { variant: ButtonVariant::Secondary, disabled: document.page == 0, onclick: move |_| {
                    if let Some(mut current) = viewer() {
                        match page_image(&current.bytes, current.page - 1) { Ok((image, _)) => { current.page -= 1; current.image = image; viewer.set(Some(current)); }, Err(error) => message.set(error) }
                    }
                }, "Página anterior" }
                Button { variant: ButtonVariant::Secondary, disabled: document.page + 1 >= document.count, onclick: move |_| {
                    if let Some(mut current) = viewer() {
                        match page_image(&current.bytes, current.page + 1) { Ok((image, _)) => { current.page += 1; current.image = image; viewer.set(Some(current)); }, Err(error) => message.set(error) }
                    }
                }, "Página siguiente" }
                Button { variant: ButtonVariant::Secondary, onclick: move |_| viewer.set(None), "Cerrar visor" }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
