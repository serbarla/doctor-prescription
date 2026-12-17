use std::mem::size_of;

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{GlobalFree, HGLOBAL};
use windows::Win32::Graphics::Gdi::{
    DeleteDC, GetDeviceCaps, StretchDIBits, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DEVMODEW,
    DIB_RGB_COLORS, DMORIENT_LANDSCAPE, DMORIENT_PORTRAIT, DMPAPER_A4, DM_FORMNAME, DM_IN_BUFFER,
    DM_ORIENTATION, DM_OUT_BUFFER, DM_PAPERLENGTH, DM_PAPERSIZE, DM_PAPERWIDTH, HDC, HORZRES,
    LOGPIXELSX, LOGPIXELSY, SP_USERABORT, SRCCOPY, VERTRES,
};
use windows::Win32::Graphics::Printing::{
    ClosePrinter, DocumentPropertiesW, OpenPrinterW, PRINTER_HANDLE,
};
use windows::Win32::Storage::Xps::{AbortDoc, EndDoc, EndPage, StartDocW, StartPage, DOCINFOW};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::UI::Controls::Dialogs::{
    PrintDlgExW, DEVNAMES, PD_DISABLEPRINTTOFILE, PD_NOCURRENTPAGE, PD_NOSELECTION, PD_PAGENUMS,
    PD_RESULT_CANCEL, PD_RESULT_PRINT, PD_RETURNDC, PD_RETURNDEFAULT,
    PD_USEDEVMODECOPIESANDCOLLATE, PRINTDLGEXW, PRINTPAGERANGE, START_PAGE_GENERAL,
};
use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;

struct Com;

impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

struct Dialog(PRINTDLGEXW);

impl Drop for Dialog {
    fn drop(&mut self) {
        unsafe {
            if !self.0.hDC.is_invalid() {
                let _ = DeleteDC(self.0.hDC);
            }
            if !self.0.hDevMode.is_invalid() {
                let _ = GlobalFree(Some(self.0.hDevMode));
            }
            if !self.0.hDevNames.is_invalid() {
                let _ = GlobalFree(Some(self.0.hDevNames));
            }
        }
    }
}

struct GlobalLockGuard(HGLOBAL);

impl Drop for GlobalLockGuard {
    fn drop(&mut self) {
        let _ = unsafe { GlobalUnlock(self.0) };
    }
}

fn apply_paper_defaults(mode: &mut DEVMODEW, width: f32, height: f32) -> i16 {
    let orientation = if width > height {
        DMORIENT_LANDSCAPE
    } else {
        DMORIENT_PORTRAIT
    } as i16;
    mode.dmFields &= !(DM_FORMNAME | DM_PAPERLENGTH | DM_PAPERWIDTH);
    mode.dmFields |= DM_ORIENTATION | DM_PAPERSIZE;
    mode.Anonymous1.Anonymous1.dmOrientation = orientation;
    mode.Anonymous1.Anonymous1.dmPaperSize = DMPAPER_A4 as i16;
    orientation
}

fn seed_printer_defaults(dialog: &Dialog, width: f32, height: f32) -> Result<(), PrintError> {
    let unsupported = || {
        PrintError::Failed(
            "La impresora predeterminada no aceptó el tamaño A4 y la orientación de la receta. Selecciona una impresora compatible como predeterminada en Windows.".into(),
        )
    };
    let names_handle = dialog.0.hDevNames;
    let mode_handle = dialog.0.hDevMode;
    unsafe {
        let names = GlobalLock(names_handle).cast::<DEVNAMES>();
        if names.is_null() {
            return Err(unsupported());
        }
        let _names = GlobalLockGuard(names_handle);
        let mode = GlobalLock(mode_handle).cast::<DEVMODEW>();
        if mode.is_null() {
            return Err(unsupported());
        }
        let _mode = GlobalLockGuard(mode_handle);
        if (*mode).dmSize as usize != size_of::<DEVMODEW>() {
            return Err(unsupported());
        }
        let name = PCWSTR(names.cast::<u16>().add((*names).wDeviceOffset as usize));
        let mut printer = PRINTER_HANDLE::default();
        OpenPrinterW(name, &mut printer, None).map_err(|_| unsupported())?;
        let required = DocumentPropertiesW(None, printer, name, None, None, 0);
        let result = if required > 0 && required as usize <= GlobalSize(mode_handle) {
            let orientation = apply_paper_defaults(&mut *mode, width, height);
            DocumentPropertiesW(
                None,
                printer,
                name,
                Some(mode),
                Some(mode),
                (DM_IN_BUFFER | DM_OUT_BUFFER).0,
            ) == 1
                && (*mode).dmFields.contains(DM_ORIENTATION | DM_PAPERSIZE)
                && (*mode).Anonymous1.Anonymous1.dmOrientation == orientation
                && (*mode).Anonymous1.Anonymous1.dmPaperSize == DMPAPER_A4 as i16
        } else {
            false
        };
        let _ = ClosePrinter(printer);
        if !result {
            return Err(unsupported());
        }
    }
    Ok(())
}

struct PrintJob {
    dc: HDC,
    active: bool,
}

impl Drop for PrintJob {
    fn drop(&mut self) {
        if self.active {
            unsafe { AbortDoc(self.dc) };
        }
    }
}

enum PrintError {
    Cancelled,
    Failed(String),
}

fn check(result: i32, operation: &str) -> Result<(), PrintError> {
    if result > 0 {
        Ok(())
    } else if result == SP_USERABORT {
        Err(PrintError::Cancelled)
    } else {
        Err(PrintError::Failed(format!(
            "{operation}: error de impresión ({result})"
        )))
    }
}

pub(super) fn print(bytes: &[u8]) -> Result<super::PrintOutcome, String> {
    match print_inner(bytes) {
        Ok(()) => Ok(super::PrintOutcome::Submitted),
        Err(PrintError::Cancelled) => Ok(super::PrintOutcome::Cancelled),
        Err(PrintError::Failed(message)) => Err(message),
    }
}

fn print_inner(bytes: &[u8]) -> Result<(), PrintError> {
    let pdf = Pdf::new(bytes.to_vec())
        .map_err(|_| PrintError::Failed("No se pudo abrir el PDF para imprimir.".into()))?;
    let pages = pdf.pages();
    let page_count = u32::try_from(pages.len())
        .map_err(|_| PrintError::Failed("El PDF tiene demasiadas páginas.".into()))?;
    if page_count == 0 {
        return Err(PrintError::Failed(
            "El PDF no tiene páginas para imprimir.".into(),
        ));
    }

    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
        .ok()
        .map_err(|_| PrintError::Failed("No se pudo iniciar la impresión.".into()))?;
    let _com = Com;
    let owner = unsafe { GetActiveWindow() };
    if owner.is_invalid() {
        return Err(PrintError::Failed(
            "No se encontró una ventana para el diálogo de impresión.".into(),
        ));
    }
    let mut ranges = [PRINTPAGERANGE::default(); 32];
    let mut dialog = Dialog(PRINTDLGEXW {
        lStructSize: size_of::<PRINTDLGEXW>() as u32,
        hwndOwner: owner,
        Flags: PD_RETURNDEFAULT,
        nMaxPageRanges: ranges.len() as u32,
        lpPageRanges: ranges.as_mut_ptr(),
        nMinPage: 1,
        nMaxPage: page_count,
        nCopies: 1,
        nStartPage: START_PAGE_GENERAL,
        ..Default::default()
    });
    unsafe { PrintDlgExW(&mut dialog.0) }.map_err(|_| {
        PrintError::Failed("Windows no devolvió una impresora predeterminada.".into())
    })?;
    let (page_width, page_height) = pages[0].render_dimensions();
    seed_printer_defaults(&dialog, page_width, page_height)?;
    dialog.0.Flags = PD_RETURNDC
        | PD_NOSELECTION
        | PD_NOCURRENTPAGE
        | PD_DISABLEPRINTTOFILE
        | PD_USEDEVMODECOPIESANDCOLLATE;
    dialog.0.nPageRanges = 0;
    dialog.0.nCopies = 1;
    unsafe { PrintDlgExW(&mut dialog.0) }
        .map_err(|_| PrintError::Failed("No se pudo abrir el diálogo de impresión.".into()))?;
    match dialog.0.dwResultAction {
        PD_RESULT_CANCEL => return Err(PrintError::Cancelled),
        PD_RESULT_PRINT => (),
        _ => {
            return Err(PrintError::Failed(
                "El diálogo de impresión devolvió un resultado inesperado.".into(),
            ))
        }
    }
    let dc = dialog.0.hDC;
    if dc.is_invalid() {
        return Err(PrintError::Failed(
            "El diálogo no devolvió una impresora.".into(),
        ));
    }
    let selected = if dialog.0.Flags.contains(PD_PAGENUMS) {
        let count = dialog.0.nPageRanges as usize;
        if count == 0 || count > ranges.len() {
            return Err(PrintError::Failed(
                "El diálogo devolvió rangos de páginas inválidos.".into(),
            ));
        }
        let mut selected = Vec::new();
        for range in &ranges[..count] {
            let first = range.nFromPage;
            let last = range.nToPage;
            if first == 0 || first > last || last > page_count {
                return Err(PrintError::Failed(
                    "El diálogo devolvió un rango de páginas inválido.".into(),
                ));
            }
            selected.extend((first - 1)..last);
        }
        selected
    } else {
        (0..page_count).collect()
    };
    let (width, height, dpi_x, dpi_y) = unsafe {
        (
            GetDeviceCaps(Some(dc), HORZRES),
            GetDeviceCaps(Some(dc), VERTRES),
            GetDeviceCaps(Some(dc), LOGPIXELSX),
            GetDeviceCaps(Some(dc), LOGPIXELSY),
        )
    };
    if width <= 0 || height <= 0 || dpi_x <= 0 || dpi_y <= 0 {
        return Err(PrintError::Failed(
            "La impresora informó dimensiones de página inválidas.".into(),
        ));
    }
    let doc = DOCINFOW {
        cbSize: size_of::<DOCINFOW>() as i32,
        lpszDocName: w!("Document"),
        ..Default::default()
    };
    check(
        unsafe { StartDocW(dc, &doc) },
        "No se pudo iniciar el trabajo",
    )?;
    let mut job = PrintJob { dc, active: true };
    let cache = RenderCache::new();
    let interpreter = InterpreterSettings::default();
    let settings = RenderSettings::default();
    for index in selected {
        let page = &pages[index as usize];
        let (page_width, page_height) = page.render_dimensions();
        if !page_width.is_finite()
            || !page_height.is_finite()
            || page_width <= 0.0
            || page_height <= 0.0
        {
            return Err(PrintError::Failed(
                "El PDF tiene dimensiones de página inválidas.".into(),
            ));
        }
        let fit = (width as f32 * 72.0 / (dpi_x as f32 * page_width))
            .min(height as f32 * 72.0 / (dpi_y as f32 * page_height))
            .min(1.0);
        let scale = fit * (dpi_x.min(dpi_y).min(150) as f32 / 72.0);
        if page_width * scale < 1.0
            || page_height * scale < 1.0
            || page_width * scale > u16::MAX as f32
            || page_height * scale > u16::MAX as f32
        {
            return Err(PrintError::Failed(
                "No se puede rasterizar la página para imprimir.".into(),
            ));
        }
        let mut pixmap = hayro::render(
            page,
            &cache,
            &interpreter,
            &settings,
            &PixmapSettings {
                x_scale: scale,
                y_scale: scale,
                bg_color: WHITE,
            },
        );
        let bitmap_width = pixmap.width() as i32;
        let bitmap_height = pixmap.height() as i32;
        for pixel in pixmap.data_as_u8_slice_mut().chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: bitmap_width,
                biHeight: -bitmap_height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let dest_width = (page_width * fit * dpi_x as f32 / 72.0).round() as i32;
        let dest_height = (page_height * fit * dpi_y as f32 / 72.0).round() as i32;
        if dest_width <= 0 || dest_height <= 0 {
            return Err(PrintError::Failed(
                "La página del PDF es demasiado pequeña para imprimir.".into(),
            ));
        }
        check(unsafe { StartPage(dc) }, "No se pudo iniciar la página")?;
        let drawn = unsafe {
            StretchDIBits(
                dc,
                (width - dest_width) / 2,
                (height - dest_height) / 2,
                dest_width,
                dest_height,
                0,
                0,
                bitmap_width,
                bitmap_height,
                Some(pixmap.data_as_u8_slice().as_ptr().cast()),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            )
        };
        check(drawn, "No se pudo dibujar la página")?;
        check(unsafe { EndPage(dc) }, "No se pudo finalizar la página")?;
    }
    check(unsafe { EndDoc(dc) }, "No se pudo enviar el trabajo")?;
    job.active = false;
    Ok(())
}

#[test]
fn offline_pdf_actions_windows_a4_print_defaults() {
    for (width, height, expected) in [
        (595.28, 841.89, DMORIENT_PORTRAIT),
        (841.89, 595.28, DMORIENT_LANDSCAPE),
    ] {
        let mut mode = DEVMODEW {
            dmFields: DM_FORMNAME | DM_PAPERLENGTH | DM_PAPERWIDTH,
            ..Default::default()
        };
        apply_paper_defaults(&mut mode, width, height);
        assert_eq!(mode.dmFields, DM_ORIENTATION | DM_PAPERSIZE);
        let paper = unsafe { mode.Anonymous1.Anonymous1 };
        assert_eq!(paper.dmPaperSize, DMPAPER_A4 as i16);
        assert_eq!(paper.dmOrientation, expected as i16);
    }
}
