use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{NSPrintInfo, NSPrintPanelResult, NSPrintSpoolJob};
use objc2_foundation::NSData;
use objc2_pdf_kit::{PDFDocument, PDFPrintScalingMode};

pub(super) fn print(bytes: &[u8]) -> Result<super::PrintOutcome, String> {
    let mtm = MainThreadMarker::new()
        .ok_or_else(|| "La impresión requiere el hilo principal.".to_string())?;
    let data = NSData::with_bytes(bytes);
    let document = unsafe { PDFDocument::initWithData(PDFDocument::alloc(), &data) }
        .ok_or_else(|| "No se pudo abrir el PDF para imprimir.".to_string())?;
    if unsafe { document.isLocked() || !document.allowsPrinting() || document.pageCount() == 0 } {
        return Err("No se puede imprimir el PDF.".to_string());
    }

    let info = NSPrintInfo::sharedPrintInfo();
    let operation = unsafe {
        document.printOperationForPrintInfo_scalingMode_autoRotate(
            Some(&info),
            PDFPrintScalingMode::PageScaleDownToFit,
            true,
            mtm,
        )
    }
    .ok_or_else(|| "No se pudo preparar la impresión del PDF.".to_string())?;
    let info = operation.printInfo();
    let result = operation.printPanel().runModalWithPrintInfo(&info);
    if result == NSPrintPanelResult::Cancelled.0 {
        return Ok(super::PrintOutcome::Cancelled);
    }
    if result != NSPrintPanelResult::Printed.0 {
        return Err("El diálogo de impresión devolvió un resultado inesperado.".to_string());
    }
    if &*info.jobDisposition() != unsafe { NSPrintSpoolJob } {
        return Err("El diálogo no seleccionó un trabajo de impresión.".to_string());
    }

    operation.setShowsPrintPanel(false);
    if operation.runOperation() {
        Ok(super::PrintOutcome::Submitted)
    } else {
        Err("La impresión falló o fue cancelada.".to_string())
    }
}
