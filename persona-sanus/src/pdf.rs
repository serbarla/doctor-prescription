use std::collections::BTreeMap;

use printpdf::{
    Color, Line, LinePoint, Mm, Op, ParsedFont, PdfDocument, PdfFontHandle, PdfPage,
    PdfSaveOptions, Point, Pt, RawImage, Rgb, TextItem, TextMatrix, XObjectId, XObjectTransform,
};
use qrcode_generator::qr::{Encoder, ErrorCorrection};
use qrcode_generator::Renderer;

use crate::forms::{
    paginate_document, parse_document, DocumentLayout, DocumentMeta, LayoutBlock, LayoutLogo,
    LayoutPanel, MedicationBlock, TableRow, TextColor, TABLE_BODY_SIZE, TABLE_HEADER_SIZE,
    TEXT_LINE_MM_PER_PT,
};

const FONT_REGULAR_BYTES: &[u8] = include_bytes!("../assets/fonts/NotoSans-Regular.ttf");
const FONT_BOLD_BYTES: &[u8] = include_bytes!("../assets/fonts/NotoSans-Bold.ttf");
const PT_PER_MM: f32 = 2.834_646;

pub fn filename(patient: &str, date: &str, doctor: &str) -> String {
    fn part(value: &str) -> String {
        let cleaned: String = value
            .chars()
            .filter(|c| {
                !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
                    && !c.is_control()
            })
            .collect();
        let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
        if collapsed.is_empty() {
            "Sin nombre".to_owned()
        } else {
            collapsed.chars().take(45).collect()
        }
    }
    format!("{}-receta-{}-{}.pdf", part(patient), date, part(doctor))
        .chars()
        .take(120)
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub enum RenderMode {
    Final {
        code: String,
        verify_url: String,
    },
    #[allow(dead_code)]
    Draft,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PdfInput {
    pub doc_json: String,
    pub values: Vec<(String, String)>,
    pub medications: Vec<MedicationBlock>,
    pub assets: Vec<(String, Vec<u8>)>,
    pub margin_mm: u32,
    pub rx_number: Option<i32>,
    pub issued_at: Option<String>,
    pub mode: RenderMode,
    pub title: String,
}

struct Fonts {
    regular: PdfFontHandle,
    bold: PdfFontHandle,
    regular_metrics: ParsedFont,
}

struct PreparedImage {
    id: XObjectId,
    width: f32,
    height: f32,
}

pub fn render(input: &PdfInput) -> Result<Vec<u8>, String> {
    let document = parse_document(&input.doc_json)
        .map_err(|_| "No se pudo leer la plantilla del documento.".to_owned())?;
    let meta = match &input.mode {
        RenderMode::Final { code, .. } => DocumentMeta {
            verification_code: Some(code.clone()),
            rx_number: input.rx_number,
            issued_at: input.issued_at.clone(),
            ..Default::default()
        },
        RenderMode::Draft => DocumentMeta {
            draft_copy: true,
            ..Default::default()
        },
    };
    let layout = paginate_document(
        &document,
        &input.values,
        input.margin_mm,
        &input.medications,
        &meta,
    )?;

    let mut font_warnings = Vec::new();
    let parsed_regular = ParsedFont::from_bytes(FONT_REGULAR_BYTES, 0, &mut font_warnings)
        .ok_or_else(|| "No se pudo cargar la tipografía del documento.".to_owned())?;
    let parsed_bold = ParsedFont::from_bytes(FONT_BOLD_BYTES, 0, &mut font_warnings)
        .ok_or_else(|| "No se pudo cargar la tipografía en negrita.".to_owned())?;
    let mut pdf = PdfDocument::new(layout.draft_notice.unwrap_or(&input.title));
    let regular_id = pdf.add_font(&parsed_regular);
    let bold_id = pdf.add_font(&parsed_bold);
    let fonts = Fonts {
        regular: PdfFontHandle::External(regular_id),
        bold: PdfFontHandle::External(bold_id),
        regular_metrics: parsed_regular,
    };

    let mut warnings = Vec::new();
    let mut images: BTreeMap<String, PreparedImage> = BTreeMap::new();
    let logo_asset_id = match &layout.logo {
        Some(LayoutLogo::Asset(id)) => Some(id),
        _ => None,
    };
    for asset_id in logo_asset_id
        .into_iter()
        .chain(
            layout
                .images
                .iter()
                .filter_map(|image| image.asset_id.as_ref()),
        )
        .filter(|id| !id.trim().is_empty())
    {
        if images.contains_key(asset_id) {
            continue;
        }
        let bytes = input
            .assets
            .iter()
            .find(|(id, _)| id == asset_id)
            .map(|(_, bytes)| bytes)
            .ok_or_else(|| "Falta una imagen requerida de la plantilla.".to_owned())?;
        let image = RawImage::decode_from_bytes(bytes, &mut warnings)
            .map_err(|_| "No se pudo leer una imagen requerida de la plantilla.".to_owned())?;
        let id = pdf.add_image(&image);
        images.insert(
            asset_id.clone(),
            PreparedImage {
                id,
                width: image.width as f32,
                height: image.height as f32,
            },
        );
    }
    let qr = match final_qr(&input.mode) {
        Some(payload) => {
            let png = qr_png(payload)
                .ok_or_else(|| "No se pudo generar el código QR de verificación.".to_owned())?;
            let image = RawImage::decode_from_bytes(&png, &mut warnings)
                .map_err(|_| "No se pudo preparar el código QR de verificación.".to_owned())?;
            Some((
                pdf.add_image(&image),
                image.width as f32,
                image.height as f32,
            ))
        }
        None => None,
    };

    let total = layout.pages.len();
    let mut pages = Vec::with_capacity(total);
    for (index, page) in layout.pages.iter().enumerate() {
        pages.push(render_page(
            page,
            &layout,
            &fonts,
            &images,
            qr.as_ref(),
            index + 1,
            total,
        ));
    }
    pdf.with_pages(pages);
    let options = PdfSaveOptions {
        image_optimization: None,
        ..Default::default()
    };
    let mut save_warnings = Vec::new();
    let bytes = pdf.save(&options, &mut save_warnings);
    if save_warnings
        .iter()
        .any(|warning| warning.severity == printpdf::PdfParseErrorSeverity::Error)
    {
        return Err("No se pudo generar el documento PDF completo.".to_owned());
    }
    Ok(bytes)
}

fn final_qr(mode: &RenderMode) -> Option<&str> {
    match mode {
        RenderMode::Final { verify_url, .. } => Some(verify_url),
        RenderMode::Draft => None,
    }
}

pub fn qr_png(payload: &str) -> Option<Vec<u8>> {
    let symbol = Encoder::new(ErrorCorrection::Medium)
        .encode_text(payload)
        .ok()?;
    Renderer::new(&symbol, 512).to_png_vec().ok()
}

pub fn color(hex: &str) -> Color {
    let bytes = hex.as_bytes();
    let (r, g, b) = if bytes.len() == 7 && bytes[0] == b'#' {
        let value = |index: usize| {
            u8::from_str_radix(&hex[index..index + 2], 16).unwrap_or(0) as f32 / 255.0
        };
        (value(1), value(3), value(5))
    } else {
        (0.0, 0.0, 0.0)
    };
    Color::Rgb(Rgb {
        r,
        g,
        b,
        icc_profile: None,
    })
}

fn text_width_mm(font: &ParsedFont, size: f32, text: &str) -> f32 {
    let units: f32 = text
        .chars()
        .map(|ch| {
            let glyph = font.lookup_glyph_index(ch as u32).unwrap_or(0);
            font.get_horizontal_advance(glyph) as f32
        })
        .sum();
    units * size / font.font_metrics.units_per_em as f32 / PT_PER_MM
}

fn push_text(
    ops: &mut Vec<Op>,
    fonts: &Fonts,
    size: f32,
    color: &Color,
    x: f32,
    y: f32,
    text: &str,
) {
    if text.is_empty() {
        return;
    }
    ops.push(Op::StartTextSection);
    ops.push(Op::SetFont {
        font: fonts.regular.clone(),
        size: Pt(size),
    });
    ops.push(Op::SetFillColor { col: color.clone() });
    ops.push(Op::SetTextMatrix {
        matrix: TextMatrix::Translate(Pt(x * PT_PER_MM), Pt(y * PT_PER_MM)),
    });
    ops.push(Op::ShowText {
        items: vec![TextItem::Text(text.to_owned())],
    });
    ops.push(Op::EndTextSection);
}
#[allow(clippy::too_many_arguments)]
fn push_text_bold_prefix(
    ops: &mut Vec<Op>,
    fonts: &Fonts,
    size: f32,
    color: &Color,
    x: f32,
    y: f32,
    prefix: &str,
    rest: &str,
) {
    if prefix.is_empty() && rest.is_empty() {
        return;
    }
    ops.push(Op::StartTextSection);
    ops.push(Op::SetFillColor { col: color.clone() });
    ops.push(Op::SetTextMatrix {
        matrix: TextMatrix::Translate(Pt(x * PT_PER_MM), Pt(y * PT_PER_MM)),
    });
    if !prefix.is_empty() {
        ops.push(Op::SetFont {
            font: fonts.bold.clone(),
            size: Pt(size),
        });
        ops.push(Op::ShowText {
            items: vec![TextItem::Text(prefix.to_owned())],
        });
    }
    if !rest.is_empty() {
        ops.push(Op::SetFont {
            font: fonts.regular.clone(),
            size: Pt(size),
        });
        ops.push(Op::ShowText {
            items: vec![TextItem::Text(rest.to_owned())],
        });
    }
    ops.push(Op::EndTextSection);
}

fn push_rule(ops: &mut Vec<Op>, x1: f32, y1: f32, x2: f32, y2: f32, color: &Color, width: f32) {
    ops.push(Op::SetOutlineColor { col: color.clone() });
    ops.push(Op::SetOutlineThickness { pt: Pt(width) });
    ops.push(Op::DrawLine {
        line: Line {
            points: vec![
                LinePoint {
                    p: Point::new(Mm(x1), Mm(y1)),
                    bezier: false,
                },
                LinePoint {
                    p: Point::new(Mm(x2), Mm(y2)),
                    bezier: false,
                },
            ],
            is_closed: false,
        },
    });
}

fn push_image(
    ops: &mut Vec<Op>,
    image: &PreparedImage,
    x: f32,
    y: f32,
    box_width: f32,
    box_height: f32,
) {
    let natural_width = image.width * 72.0 / 300.0;
    let natural_height = image.height * 72.0 / 300.0;
    if natural_width <= 0.0 || natural_height <= 0.0 {
        return;
    }
    let max_width = box_width * PT_PER_MM;
    let max_height = box_height * PT_PER_MM;
    let scale = (max_width / natural_width).min(max_height / natural_height);
    ops.push(Op::UseXobject {
        id: image.id.clone(),
        transform: XObjectTransform {
            translate_x: Some(Pt(x * PT_PER_MM)),
            translate_y: Some(Pt(y * PT_PER_MM)),
            scale_x: Some(scale),
            scale_y: Some(scale),
            dpi: Some(300.0),
            ..Default::default()
        },
    });
}

fn text_color(layout: &DocumentLayout, text_color: &TextColor) -> Color {
    match text_color {
        TextColor::Primary => color(&layout.primary),
        TextColor::Accent => color(&layout.accent),
        TextColor::Ink => color("#111111"),
        TextColor::Muted => color("#555555"),
    }
}
#[allow(clippy::too_many_arguments)]
fn render_page(
    page: &crate::forms::LayoutPage,
    layout: &DocumentLayout,
    fonts: &Fonts,
    images: &BTreeMap<String, PreparedImage>,
    qr: Option<&(XObjectId, f32, f32)>,
    page_number: usize,
    total: usize,
) -> PdfPage {
    let muted = color("#555555");
    let mut ops = Vec::new();

    let page_width = layout.page_width_mm;
    let page_height = layout.page_height_mm;
    let margin = layout.margin_mm as f32;

    for panel in &page.panels {
        render_panel(
            &mut ops,
            panel,
            layout,
            fonts,
            images,
            qr,
            page_width,
            page_height,
            margin,
        );
    }

    if let Some(notice) = layout.draft_notice {
        push_text_bold_prefix(
            &mut ops,
            fonts,
            10.0,
            &color("#4d0037"),
            5.0,
            2.0,
            notice,
            "",
        );
    }

    let page_label = format!("Página {page_number} de {total}");
    push_text(
        &mut ops,
        fonts,
        8.5,
        &muted,
        page_width - 5.0 - text_width_mm(&fonts.regular_metrics, 8.5, &page_label),
        2.0,
        &page_label,
    );
    PdfPage::new(Mm(page_width), Mm(page_height), ops)
}
#[allow(clippy::too_many_arguments)]
fn render_panel(
    ops: &mut Vec<Op>,
    panel: &LayoutPanel,
    layout: &DocumentLayout,
    fonts: &Fonts,
    images: &BTreeMap<String, PreparedImage>,
    qr: Option<&(XObjectId, f32, f32)>,
    page_width: f32,
    page_height: f32,
    margin: f32,
) {
    let panel_x = panel.x_mm;
    let panel_width = panel.width_mm;
    let mut y = page_height - margin;

    if panel.has_letterhead {
        let x = panel_x + panel_width - 18.0;
        match layout.logo.as_ref() {
            Some(LayoutLogo::Asset(id)) => {
                if let Some(logo) = images.get(id) {
                    push_image(ops, logo, x, y - 18.0, 18.0, 18.0);
                }
            }
            Some(LayoutLogo::Placeholder(label)) => {
                let offset = (18.0 - text_width_mm(&fonts.regular_metrics, 8.0, label)) / 2.0;
                push_text(
                    ops,
                    fonts,
                    8.0,
                    &color("#555555"),
                    x + offset,
                    y - 9.0,
                    label,
                );
            }
            None => {}
        }
    }

    for block in &panel.blocks {
        match block {
            LayoutBlock::Text {
                lines,
                size_pt,
                bold,
                color,
                bold_prefix,
            } => {
                let color_value = text_color(layout, color);
                let baseline_offset = (-fonts.regular_metrics.font_metrics.descent).max(0.0)
                    * size_pt
                    / fonts.regular_metrics.font_metrics.units_per_em as f32
                    / PT_PER_MM
                    + 0.1;
                for line in lines {
                    y -= size_pt * TEXT_LINE_MM_PER_PT;
                    if let Some(prefix) = bold_prefix
                        .as_ref()
                        .filter(|prefix| line.starts_with(prefix.as_str()))
                    {
                        let rest = line.strip_prefix(prefix).unwrap_or(line.as_str());
                        push_text_bold_prefix(
                            ops,
                            fonts,
                            *size_pt,
                            &color_value,
                            panel_x,
                            y + baseline_offset,
                            prefix,
                            rest,
                        );
                    } else {
                        if *bold {
                            push_text_bold_prefix(
                                ops,
                                fonts,
                                *size_pt,
                                &color_value,
                                panel_x,
                                y + baseline_offset,
                                line,
                                "",
                            );
                        } else {
                            push_text(
                                ops,
                                fonts,
                                *size_pt,
                                &color_value,
                                panel_x,
                                y + baseline_offset,
                                line,
                            );
                        }
                    }
                }
            }
            LayoutBlock::Rule => {
                y -= 1.0;
                push_rule(
                    ops,
                    panel_x,
                    y,
                    panel_x + panel_width,
                    y,
                    &primary_for_layout(layout),
                    1.8,
                );
                y -= 1.0;
            }
            LayoutBlock::Table {
                header,
                rows,
                col_weights,
            } => {
                y = render_table(
                    ops,
                    fonts,
                    panel_x,
                    y,
                    panel_width,
                    header,
                    rows,
                    col_weights,
                );
            }
            LayoutBlock::Image { slot_index } => {
                y -= 29.0;
                if let Some(prepared) = layout
                    .images
                    .get(*slot_index)
                    .and_then(|image| image.asset_id.as_ref())
                    .and_then(|id| images.get(id))
                {
                    push_image(ops, prepared, panel_x, y, panel_width, 27.0);
                }
            }
            LayoutBlock::ImagePlaceholder(label) => {
                y -= 29.0;
                let offset =
                    (panel_width - text_width_mm(&fonts.regular_metrics, 8.0, label)) / 2.0;
                push_text(
                    ops,
                    fonts,
                    8.0,
                    &color("#555555"),
                    panel_x + offset,
                    y + 14.5,
                    label,
                );
            }
            LayoutBlock::Spacer { height_mm } => {
                y -= *height_mm;
            }
            LayoutBlock::Qr { label } => {
                let qr_size = if page_width > page_height { 18.0 } else { 25.0 };
                let qr_x = panel_x + panel_width - qr_size;
                let qr_y = margin + 2.0;
                if let Some(label) = label {
                    let offset =
                        (qr_size - text_width_mm(&fonts.regular_metrics, 7.0, label)) / 2.0;
                    push_text(
                        ops,
                        fonts,
                        7.0,
                        &color("#555555"),
                        qr_x + offset,
                        qr_y + qr_size / 2.0,
                        label,
                    );
                } else if let Some((id, width, height)) = qr {
                    let prepared = PreparedImage {
                        id: id.clone(),
                        width: *width,
                        height: *height,
                    };
                    push_image(ops, &prepared, qr_x, qr_y, qr_size, qr_size);
                }
                y = y.min(qr_y + qr_size + 2.0);
            }
        }
    }
}

fn primary_for_layout(layout: &DocumentLayout) -> Color {
    color(&layout.primary)
}
#[allow(clippy::too_many_arguments)]
fn render_table(
    ops: &mut Vec<Op>,
    fonts: &Fonts,
    panel_x: f32,
    mut y: f32,
    panel_width: f32,
    header: &[String],
    rows: &[TableRow],
    col_weights: &[f32],
) -> f32 {
    let border_color = color("#111111");
    let cell_widths: Vec<f32> = col_weights
        .iter()
        .map(|weight| panel_width * weight)
        .collect();

    let header_row_height = header
        .iter()
        .enumerate()
        .map(|(index, caption)| {
            let width = cell_widths.get(index).copied().unwrap_or(panel_width);
            let lines =
                crate::forms::wrap_table_text(caption, width, TABLE_HEADER_SIZE).len() as f32;
            lines * TABLE_HEADER_SIZE * 0.4 + 1.5
        })
        .fold(0.0, f32::max)
        .max(5.0);

    let row_heights: Vec<f32> = rows
        .iter()
        .map(|row| {
            if row.span_all {
                let lines = crate::forms::wrap_table_text(
                    &row.cells.join(" "),
                    panel_width,
                    TABLE_BODY_SIZE,
                )
                .len() as f32;
                lines * TABLE_BODY_SIZE * 0.4 + 1.5
            } else {
                row.cells
                    .iter()
                    .enumerate()
                    .map(|(index, cell)| {
                        let width = cell_widths.get(index).copied().unwrap_or(panel_width);
                        let lines = crate::forms::wrap_table_text(cell, width, TABLE_BODY_SIZE)
                            .len() as f32;
                        lines * TABLE_BODY_SIZE * 0.4 + 1.5
                    })
                    .fold(0.0, f32::max)
                    .max(5.0)
            }
        })
        .collect();

    let table_height = header_row_height + row_heights.iter().sum::<f32>();
    y -= table_height;

    let mut current_y = y + table_height;
    let top_y = current_y;

    current_y -= header_row_height;
    for (index, caption) in header.iter().enumerate() {
        let x = panel_x + cell_widths.iter().take(index).sum::<f32>();
        let width = cell_widths.get(index).copied().unwrap_or(panel_width);
        let lines = crate::forms::wrap_table_text(caption, width, TABLE_HEADER_SIZE);
        let line_height = TABLE_HEADER_SIZE * 0.4;
        let block_height = lines.len() as f32 * line_height;
        let start_y =
            current_y + (header_row_height - block_height) / 2.0 + block_height - line_height;
        for (line_index, line) in lines.iter().enumerate() {
            push_text(
                ops,
                fonts,
                TABLE_HEADER_SIZE,
                &color("#111111"),
                x + (width - text_width_mm(&fonts.regular_metrics, TABLE_HEADER_SIZE, line)) / 2.0,
                start_y - line_index as f32 * line_height,
                line,
            );
        }
    }

    for (row_index, row) in rows.iter().enumerate() {
        let row_height = row_heights[row_index];
        current_y -= row_height;
        if row.span_all {
            let lines =
                crate::forms::wrap_table_text(&row.cells.join(" "), panel_width, TABLE_BODY_SIZE);
            let line_height = TABLE_BODY_SIZE * 0.4;
            for (line_index, line) in lines.iter().enumerate() {
                push_text_bold_prefix(
                    ops,
                    fonts,
                    TABLE_BODY_SIZE,
                    &color("#111111"),
                    panel_x + 1.0,
                    current_y + row_height - line_height - line_index as f32 * line_height,
                    if row.bold { line } else { "" },
                    if row.bold { "" } else { line },
                );
            }
        } else {
            for (cell_index, cell) in row.cells.iter().enumerate() {
                let x = panel_x + cell_widths.iter().take(cell_index).sum::<f32>();
                let width = cell_widths.get(cell_index).copied().unwrap_or(panel_width);
                let lines = crate::forms::wrap_table_text(cell, width, TABLE_BODY_SIZE);
                let line_height = TABLE_BODY_SIZE * 0.4;
                for (line_index, line) in lines.iter().enumerate() {
                    push_text_bold_prefix(
                        ops,
                        fonts,
                        TABLE_BODY_SIZE,
                        &color("#111111"),
                        x + 1.0,
                        current_y + row_height - line_height - line_index as f32 * line_height,
                        if row.bold { line } else { "" },
                        if row.bold { "" } else { line },
                    );
                }
            }
        }
    }

    let mut x = panel_x;
    push_rule(
        ops,
        panel_x,
        top_y,
        panel_x + panel_width,
        top_y,
        &border_color,
        0.4,
    );
    push_rule(
        ops,
        panel_x,
        y,
        panel_x + panel_width,
        y,
        &border_color,
        0.4,
    );
    push_rule(ops, panel_x, top_y, panel_x, y, &border_color, 0.4);
    for width in cell_widths.iter().take(cell_widths.len().saturating_sub(1)) {
        x += width;
        push_rule(
            ops,
            x,
            top_y,
            x,
            top_y - header_row_height,
            &border_color,
            0.4,
        );
        let mut row_top = top_y - header_row_height;
        for (row, height) in rows.iter().zip(&row_heights) {
            if !row.span_all {
                push_rule(ops, x, row_top, x, row_top - height, &border_color, 0.4);
            }
            row_top -= height;
        }
    }
    push_rule(
        ops,
        panel_x + panel_width,
        top_y,
        panel_x + panel_width,
        y,
        &border_color,
        0.4,
    );
    let mut row_y = top_y;
    push_rule(
        ops,
        panel_x,
        row_y - header_row_height,
        panel_x + panel_width,
        row_y - header_row_height,
        &border_color,
        0.4,
    );
    row_y -= header_row_height;
    for row_height in &row_heights {
        row_y -= *row_height;
        push_rule(
            ops,
            panel_x,
            row_y,
            panel_x + panel_width,
            row_y,
            &border_color,
            0.4,
        );
    }

    y
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{ImageSlot, TemplateDocument};
    use base64::Engine;

    const SYNTHETIC_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAADAAAAAgCAYAAABU1PscAAAAAXNSR0IArs4c6QAAADhlWElmTU0AKgAAAAgAAYdpAAQAAAABAAAAGgAAAAAAAqACAAQAAAABAAAAMKADAAQAAAABAAAAIAAAAACYH9m0AAAAoElEQVRYCe2WzQqAMAyDN/Gl1av62hM85TIIZVsoxFOQ0p98Y10t99FK4m9L3PvfugdQE0xPYB/pYLteKl19TiqOCUpPwAMwmGfGmMBMd5ncNfKUYG8bpgGMidxOPkLooEKbgMJ1rGkC6IZCm4DCdayZnkBoE6MDqNkNHdm4WAd1egIeAHEqtAkoXMeaQ28hTLxK+witcrpXxwR6zqz6/wGp9REvkC++gwAAAABJRU5ErkJggg==";
    const SYNTHETIC_JPEG: &str = concat!(
        "/9j/4AAQSkZJRgABAQAASABIAAD/4QBARXhpZgAATU0AKgAAAAgAAYdpAAQAAAABAAAAGgAAAAAAAqACAAQAAAABAAAAMKADAAQAAAABAAAAIAAAAAD/wAARCAAgADADASIAAhEBAxEB/8QAHwAAAQUBAQEBAQEAAAAAAAAAAAECAwQFBgcICQoL/8QAtRAAAgEDAwIEAwUFBAQAAAF9AQIDAAQRBRIhMUEGE1FhByJxFDKBkaEII0KxwRVS0fAkM2JyggkKFhcYGRolJicoKSo0NTY3ODk6Q0RFRkdISUpTVFVWV1hZWmNkZWZnaGlqc3R1dnd4eXqDhIWGh4iJipKTlJWWl5iZmqKjpKWmp6ipqrKztLW2t7i5usLDxMXGx8jJytLT1NXW19jZ2uHi4+Tl5ufo6erx8vP09fb3+Pn6/8QAHwEAAwEBAQEBAQEBAQAAAAAAAAECAwQFBgcICQoL/8QAtREAAgECBAQDBAcFBAQAAQJ3AAECAxEEBSExBhJBUQdhcRMiMoEIFEKRobHBCSMzUvAVYnLRChYkNOEl8RcYGRomJygpKjU2Nzg5OkNERUZHSElKU1RVVldYWVpjZGVmZ2hpanN0dXZ3eHl6goOEhYaHiImKkpOUlZaXmJmaoqOkpaanqKmqsrO0tba3uLm6wsPExcbHyMnK0tPU1dbX2Nna4uPk5ebn6Onq8vP09fb3+Pn6/9sAQwACAgICAgIDAgIDBQMDAwUGBQUFBQYIBgYGBgYICggICAgICAoKCgoKCgoKDAwMDAwMDg4ODg4PDw8PDw8PDw8P/9sAQwECAgIEBAQHBAQHEAsJCxAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQ/90ABAAD/9oADAMBAAIRAxEAPwD7xs7S4v7uCxtE8ye5dY41yBudzhRk4AyT3rvP+FT/ABA/6BX/AJHg/wDi65DQXvotc06TTI1lvEuYTCjcK0ocbAeRwTgHkfUV9L/238bf+hfsf++1/wDkiv8APbw84TyzMaNWePhiJOLSXsYcytb7XuSs/uP6C4hzXE4ecY0JU0mvtuz+WqPF/wDhU/xA/wCgV/5Hg/8Ai6P+FT/ED/oFf+R4P/i69o/tv42/9C/Y/wDfa/8AyRR/bfxt/wChfsf++1/+SK/Q/wDiGPDn/PnHf+Cn/wDKj57/AFmzH+eh/wCBf/bHi/8Awqf4gf8AQK/8jwf/ABdcHeWlxYXc9jdp5c9s7RyLkHa6HDDIyDgjtXs958afGthdz2N3Y2Mc9s7RyLskO10OGGRKQcEdq8c1K+m1TUbrU7gKst3K8zhchQ0jFiBkk4yeOa/JuNMDw7RhCOTVKsp3akqiSsvK0Y633PrMmrZhNt4yMVG2nLf/ADZ//9D7+0F76LXNOk0yNZbxLmEwo3CtKHGwHkcE4B5H1FfS/wDbfxt/6F+x/wC+1/8Akivl/Tb6bS9RtdTtwrS2kqTIGyVLRsGAOCDjI55r1v8A4Xp4t/59LH/v3L/8dr+AvDLifL8BQrQxmMrUW2mlS5bPTd3jLU/fOJcsxFecHRownZfavp6WaPRf7b+Nv/Qv2P8A32v/AMkVwV58afGthdz2N3Y2Mc9s7RyLskO10OGGRKQcEdqr/wDC9PFv/PpY/wDfuX/47XkmpX02qajdancBVlu5XmcLkKGkYsQMknGTxzXu8YeJqp04PI8yrylf3vactrdLWitbnDlHDPNKX13DU0unLf8AVsNSvptU1G61O4CrLdyvM4XIUNIxYgZJOMnjmqVFFfgdarKpN1Ju7bu/Vn3kIKKUVsj/2Q=="
    );

    fn input(document: &TemplateDocument, mode: RenderMode) -> PdfInput {
        PdfInput {
            doc_json: serde_json::to_string(document).unwrap(),
            values: Vec::new(),
            medications: Vec::new(),
            assets: Vec::new(),
            margin_mm: 15,
            rx_number: None,
            issued_at: None,
            mode,
            title: "Prueba".to_owned(),
        }
    }

    #[test]
    fn offline_pdf_actions_qr_is_only_rendered_for_final_documents() {
        let document = parse_document(&crate::forms::default_document_json()).unwrap();
        let draft = input(&document, RenderMode::Draft);
        let mut final_input = draft.clone();
        let url = "https://example.test/verify/AAAA-BBBB-CCCC-DDDD";
        final_input.mode = RenderMode::Final {
            code: "AAAA-BBBB-CCCC-DDDD".to_owned(),
            verify_url: url.to_owned(),
        };
        assert_eq!(final_qr(&draft.mode), None);
        assert_eq!(final_qr(&final_input.mode), Some(url));
        let count_images = |input: &PdfInput| {
            let bytes = render(input).unwrap();
            let pdf = PdfDocument::parse(&bytes, &Default::default(), &mut Vec::new()).unwrap();
            pdf.pages
                .iter()
                .flat_map(|page| &page.ops)
                .filter(|op| matches!(op, Op::UseXobject { .. }))
                .count()
        };
        assert_eq!(count_images(&draft), 0);
        assert!(count_images(&final_input) > 0);
    }

    #[test]
    fn offline_pdf_actions_invalid_document_and_required_image_fail_visibly() {
        let mut document = parse_document(&crate::forms::default_document_json()).unwrap();
        document.letterhead.logo_asset_id = Some("pinned-logo".into());
        let mut issued = input(
            &document,
            RenderMode::Final {
                code: "AAAA-BBBB-CCCC-DDDD".into(),
                verify_url: "https://example.test/verify/AAAA-BBBB-CCCC-DDDD".into(),
            },
        );
        assert_eq!(
            render(&issued).unwrap_err(),
            "Falta una imagen requerida de la plantilla."
        );
        issued
            .assets
            .push(("pinned-logo".into(), b"not an image".to_vec()));
        assert_eq!(
            render(&issued).unwrap_err(),
            "No se pudo leer una imagen requerida de la plantilla."
        );
        issued.doc_json = "not a document".into();
        assert_eq!(
            render(&issued).unwrap_err(),
            "No se pudo leer la plantilla del documento."
        );
    }

    #[test]
    fn offline_pdf_actions_issued_pdf_decodes_verification_url_independently() {
        let document = parse_document(&crate::forms::default_document_json()).unwrap();
        let code = "17B7-C512-6286-493F";
        for origin in [
            "http://localhost:8091",
            "http://127.0.0.1:8092",
            "https://example.test",
        ] {
            let url = format!("{origin}/verify/{code}");
            let issued = input(
                &document,
                RenderMode::Final {
                    code: code.into(),
                    verify_url: url.clone(),
                },
            );
            let bytes = render(&issued).unwrap();
            let pdf = PdfDocument::parse(&bytes, &Default::default(), &mut Vec::new()).unwrap();
            let mut payloads = Vec::new();
            for (id, object) in &pdf.resources.xobjects.map {
                if !pdf
                    .pages
                    .iter()
                    .flat_map(|page| &page.ops)
                    .any(|op| matches!(op, Op::UseXobject { id: used, .. } if used == id))
                {
                    continue;
                }
                let printpdf::XObject::External(image) = object else {
                    continue;
                };
                let Some(printpdf::DictItem::Int(width)) = image.stream.dict.get("Width") else {
                    continue;
                };
                let Some(printpdf::DictItem::Int(height)) = image.stream.dict.get("Height") else {
                    continue;
                };
                if image.stream.dict.get("BitsPerComponent") != Some(&printpdf::DictItem::Int(1)) {
                    continue;
                }
                let (width, height) = (*width as usize, *height as usize);
                let packed = image.stream.decompressed_content();
                let stride = width.div_ceil(8);
                assert_eq!(packed.len(), stride * height);
                let pixels: Vec<u8> = (0..height)
                    .flat_map(|y| {
                        let packed = &packed;
                        (0..width).map(move |x| {
                            if packed[y * stride + x / 8] & (0x80 >> (x % 8)) != 0 {
                                255
                            } else {
                                0
                            }
                        })
                    })
                    .collect();
                let mut decoder = quirc::QrCoder::new().unwrap();
                for result in decoder.codes(&pixels, width as u32, height as u32).unwrap() {
                    payloads.push(result.unwrap().payload);
                }
            }
            assert_eq!(payloads, vec![url.into_bytes()]);
        }
    }

    #[test]
    fn offline_pdf_actions_issued_pdf_preserves_snapshot_content_and_qr() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../fixtures/golden-a4.json")).unwrap();
        let mut document = parse_document(&fixture["doc_json"].to_string()).unwrap();
        document.letterhead.logo_asset_id = Some("pinned-logo".into());
        document.images.push(ImageSlot {
            asset_id: Some("pinned-image".into()),
            caption: "Imagen fijada".into(),
        });
        let code = "17B7-C512-6286-493F";
        let url = format!("https://example.test/verify/{code}");
        let mut issued = input(
            &document,
            RenderMode::Final {
                code: code.into(),
                verify_url: url.clone(),
            },
        );
        issued.values = fixture["variables"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(key, value)| (key.clone(), value.as_str().unwrap().to_owned()))
            .collect();
        issued
            .values
            .iter_mut()
            .find(|(key, _)| key == "patient.name")
            .unwrap()
            .1 = "Paciente sintético".into();
        issued.medications = serde_json::from_value(fixture["medications"].clone()).unwrap();
        issued.rx_number = Some(1);
        issued.issued_at = Some("12-11-2026 19:15".into());
        let decode = |data| {
            base64::engine::general_purpose::STANDARD
                .decode(data)
                .unwrap()
        };
        issued.assets = vec![
            ("pinned-logo".into(), decode(SYNTHETIC_PNG)),
            ("pinned-image".into(), decode(SYNTHETIC_JPEG)),
        ];
        let bytes = render(&issued).unwrap();
        let pdf = PdfDocument::parse(&bytes, &Default::default(), &mut Vec::new()).unwrap();
        let text = pdf
            .pages
            .iter()
            .flat_map(|page| page.extract_text(&pdf.resources))
            .collect::<Vec<_>>()
            .join(" ");
        for expected in [
            "Paciente sintético",
            "Diagnóstico de prueba",
            "400 mg",
            "500 mg",
            "Imagen fijada",
            "000001",
            "12-11-2026 19:15",
            code,
        ] {
            assert!(text.contains(expected), "missing {expected}");
        }
        assert!(text.find("Ibuprofeno").unwrap() < text.find("Paracetamol").unwrap());
        assert!(!text.contains("BORRADOR — NO EMITIDO"));

        let used = |id| {
            pdf.pages
                .iter()
                .flat_map(|page| &page.ops)
                .any(|op| matches!(op, Op::UseXobject { id: used_id, .. } if used_id == id))
        };
        for (_, asset) in &issued.assets {
            let expected = RawImage::decode_from_bytes(asset, &mut Vec::new()).unwrap();
            assert!(
                pdf.resources.xobjects.map.iter().any(|(id, object)| {
                    used(id)
                        && matches!(object, printpdf::XObject::Image(image)
                    if image.width == expected.width && image.height == expected.height
                        && image.pixels == expected.pixels)
                }),
                "pinned image pixels missing from PDF"
            );
        }
        let symbol = Encoder::new(ErrorCorrection::Medium)
            .encode_text(&url)
            .unwrap();
        let expected_png = Renderer::new(&symbol, 512).to_png_vec().unwrap();
        let expected = RawImage::decode_from_bytes(&expected_png, &mut Vec::new()).unwrap();
        let printpdf::RawImageData::U8(pixels) = expected.pixels else {
            panic!("unexpected QR pixels")
        };
        let packed: Vec<u8> = pixels
            .chunks(expected.width)
            .flat_map(|row| {
                row.chunks(8).map(|chunk| {
                    chunk.iter().enumerate().fold(0u8, |bits, (i, pixel)| {
                        bits | (u8::from(*pixel != 0) << (7 - i))
                    })
                })
            })
            .collect();
        assert!(pdf.resources.xobjects.map.iter().any(|(id, object)| {
            used(id) && matches!(object, printpdf::XObject::External(image)
                if image.stream.dict.get("Width") == Some(&printpdf::DictItem::Int(expected.width as i64))
                    && image.stream.dict.get("Height") == Some(&printpdf::DictItem::Int(expected.height as i64))
                    && image.stream.decompressed_content() == packed)
        }), "verification QR pixels missing from PDF");
    }

    #[test]
    fn pdf_fidelity_offline_pdf_actions_online_first_prescriptions_draft_pdf_uses_text_slots_without_cached_assets(
    ) {
        use crate::forms::{Orientation, Panel, Section};

        let mut document = TemplateDocument::default();
        document.page.orientation = Orientation::Landscape;
        document.page.panel_count = 2;
        document.letterhead.logo_asset_id = Some("logo".into());
        document.images = vec![
            ImageSlot {
                asset_id: Some("library".into()),
                caption: "Leyenda clínica".into(),
            },
            ImageSlot {
                asset_id: None,
                caption: String::new(),
            },
        ];
        document.panels[0].sections.insert(2, Section::FreeText {
            title: String::new(),
            text: format!("{{{{prescription.number}}}} {{{{prescription.date}}}} {{{{prescription.time}}}}\n{}", "Instrucción clínica.\n".repeat(48)),
        });
        document.panels.push(Panel {
            title: String::new(),
            sections: vec![Section::Letterhead, Section::SignatureQr],
        });
        let mut draft = input(&document, RenderMode::Draft);
        draft.values = vec![
            ("patient.name".into(), "Paciente sintético".into()),
            ("prescription.number".into(), "654321".into()),
            ("prescription.date".into(), "03-02-2041".into()),
            ("prescription.time".into(), "23:59".into()),
        ];
        draft.medications = vec![MedicationBlock {
            name: "Medicina sintética".into(),
            dose: "12 mg".into(),
            ..Default::default()
        }];
        draft.rx_number = Some(987654);
        draft.issued_at = Some("2042-09-10 11:12".into());
        let decode = |bytes| {
            base64::engine::general_purpose::STANDARD
                .decode(bytes)
                .unwrap()
        };
        for assets in [
            vec![
                ("logo".into(), decode(SYNTHETIC_PNG)),
                ("library".into(), decode(SYNTHETIC_JPEG)),
            ],
            Vec::new(),
        ] {
            draft.assets = assets;
            let bytes = render(&draft).unwrap();
            let pdf = PdfDocument::parse(&bytes, &Default::default(), &mut Vec::new()).unwrap();
            assert!(pdf.resources.xobjects.map.is_empty());
            assert!(pdf.pages.len() > 1);
            let mut qr_slots = 0;
            let mut text = String::new();
            for page in &pdf.pages {
                let page_text = page.extract_text(&pdf.resources).join(" ");
                assert!(page_text.contains("BORRADOR — NO EMITIDO"));
                assert_eq!(page_text.matches("Logo").count(), 2);
                assert_eq!(page_text.matches("Imagen de la clínica").count(), 2);
                qr_slots += page_text.matches("Código QR").count();
                text.push_str(&page_text);
            }
            assert_eq!(qr_slots, 2);
            for expected in [
                "Paciente sintético",
                "Medicina sintética",
                "12 mg",
                "Instrucción clínica",
                "Leyenda clínica",
            ] {
                assert!(text.contains(expected), "{expected}");
            }
            for omitted in [
                "654321",
                "03-02-2041",
                "23:59",
                "987654",
                "2042-09-10",
                "Código de verificación",
                "/verify/",
            ] {
                assert!(!text.contains(omitted), "{omitted}");
            }
        }
    }

    #[test]
    fn pdf_fidelity_text_descenders_clear_following_table_border() {
        let regular = ParsedFont::from_bytes(FONT_REGULAR_BYTES, 0, &mut Vec::new()).unwrap();
        let bold = ParsedFont::from_bytes(FONT_BOLD_BYTES, 0, &mut Vec::new()).unwrap();
        let mut pdf = PdfDocument::new("Prueba");
        let fonts = Fonts {
            regular: PdfFontHandle::External(pdf.add_font(&regular)),
            bold: PdfFontHandle::External(pdf.add_font(&bold)),
            regular_metrics: regular,
        };
        let panel = LayoutPanel {
            x_mm: 15.0,
            width_mm: 180.0,
            has_letterhead: false,
            blocks: vec![
                LayoutBlock::Text {
                    lines: vec!["Diagnóstico sintético".to_owned()],
                    size_pt: 10.0,
                    bold: false,
                    color: TextColor::Ink,
                    bold_prefix: None,
                },
                LayoutBlock::Table {
                    header: vec!["Medicamento".to_owned()],
                    rows: Vec::new(),
                    col_weights: vec![1.0],
                },
                LayoutBlock::Text {
                    lines: vec!["RECEPCIÓN MEDICACIÓN".to_owned()],
                    size_pt: 10.0,
                    bold: true,
                    color: TextColor::Ink,
                    bold_prefix: None,
                },
            ],
        };
        let layout = DocumentLayout::default();
        let mut ops = Vec::new();
        render_panel(
            &mut ops,
            &panel,
            &layout,
            &fonts,
            &BTreeMap::new(),
            None,
            210.0,
            297.0,
            15.0,
        );
        let baseline = ops
            .iter()
            .find_map(|op| match op {
                Op::SetTextMatrix { matrix } => Some(matrix.as_array()[5]),
                _ => None,
            })
            .unwrap();
        let border = ops
            .iter()
            .find_map(|op| match op {
                Op::DrawLine { line } => line.points.first().map(|point| point.p.y.0),
                _ => None,
            })
            .unwrap();
        let descent = -(fonts.regular_metrics.font_metrics.descent as f32) * 10.0
            / fonts.regular_metrics.font_metrics.units_per_em as f32;
        assert!(baseline - descent > border);
        let following_baseline = ops
            .iter()
            .filter_map(|op| match op {
                Op::SetTextMatrix { matrix } => Some(matrix.as_array()[5]),
                _ => None,
            })
            .last()
            .unwrap();
        let bottom_border = ops
            .iter()
            .filter_map(|op| match op {
                Op::DrawLine { line } => line.points.first().map(|point| point.p.y.0),
                _ => None,
            })
            .fold(f32::INFINITY, f32::min);
        let ascent = bold.font_metrics.ascent * 10.0 / bold.font_metrics.units_per_em as f32;
        assert!(following_baseline + ascent < bottom_border);
    }

    #[test]
    fn pdf_fidelity_serialized_header_is_centered() {
        let regular = ParsedFont::from_bytes(FONT_REGULAR_BYTES, 0, &mut Vec::new()).unwrap();
        let bold = ParsedFont::from_bytes(FONT_BOLD_BYTES, 0, &mut Vec::new()).unwrap();
        let mut pdf = PdfDocument::new("Prueba");
        let fonts = Fonts {
            regular: PdfFontHandle::External(pdf.add_font(&regular)),
            bold: PdfFontHandle::External(pdf.add_font(&bold)),
            regular_metrics: regular,
        };
        let mut ops = Vec::new();
        render_table(
            &mut ops,
            &fonts,
            10.0,
            200.0,
            100.0,
            &["CANTIDAD".to_owned(), "DOSIS".to_owned()],
            &[
                TableRow {
                    cells: vec!["Medicación".into(), "10 mg".into()],
                    ..Default::default()
                },
                TableRow {
                    cells: vec!["Medicación".into(), "20 mg".into()],
                    bold: true,
                    span_all: false,
                },
                TableRow {
                    cells: vec!["Observación clínica".into()],
                    bold: true,
                    span_all: true,
                },
            ],
            &[0.5, 0.5],
        );
        pdf.with_pages(vec![PdfPage::new(Mm(210.0), Mm(297.0), ops)]);
        let bytes = pdf.save(&Default::default(), &mut Vec::new());
        if let Some(directory) = std::env::var_os("PDF_FIDELITY_OUTPUT_DIR") {
            std::fs::write(
                std::path::Path::new(&directory).join("table-weights.pdf"),
                &bytes,
            )
            .unwrap();
        }
        let parsed = PdfDocument::parse(&bytes, &Default::default(), &mut Vec::new()).unwrap();
        let mut active_font = None;
        let mut runs = Vec::new();
        for op in &parsed.pages[0].ops {
            match op {
                Op::SetFont { font, .. } => active_font = Some(font),
                Op::ShowText { .. } => runs.push(active_font.unwrap()),
                _ => {}
            }
        }
        let [_, _, first, second, third, fourth, spanning] = runs.as_slice() else {
            panic!("unexpected table text runs: {runs:?}");
        };
        assert_eq!(first, second);
        assert_ne!(first, third);
        assert_eq!(third, fourth);
        assert_eq!(third, spanning);
        let x = parsed.pages[0]
            .ops
            .iter()
            .find_map(|op| match op {
                Op::SetTextMatrix { matrix } => Some(matrix.as_array()[4] / PT_PER_MM),
                _ => None,
            })
            .unwrap();
        let width = text_width_mm(&fonts.regular_metrics, TABLE_HEADER_SIZE, "CANTIDAD");
        assert!((x + width / 2.0 - 35.0).abs() < 0.1);
    }

    #[test]
    fn pdf_fidelity_golden_fixtures_render_actual_values() {
        for (name, fixture) in [
            ("golden-a4.pdf", include_str!("../fixtures/golden-a4.json")),
            (
                "golden-hvq.pdf",
                include_str!("../fixtures/golden-hvq.json"),
            ),
        ] {
            let fixture: serde_json::Value = serde_json::from_str(fixture).unwrap();
            let meta = &fixture["meta"];
            let draft_copy = meta["draft_copy"].as_bool().unwrap();
            let mode = if draft_copy {
                RenderMode::Draft
            } else {
                RenderMode::Final {
                    code: meta["verification_code"].as_str().unwrap().to_owned(),
                    verify_url: format!(
                        "https://example.test/verify/{}",
                        meta["verification_code"].as_str().unwrap()
                    ),
                }
            };
            let pdf_input = PdfInput {
                doc_json: fixture["doc_json"].to_string(),
                values: fixture["variables"]
                    .as_object()
                    .unwrap()
                    .iter()
                    .map(|(key, value)| (key.clone(), value.as_str().unwrap().to_owned()))
                    .collect(),
                medications: serde_json::from_value(fixture["medications"].clone()).unwrap(),
                assets: Vec::new(),
                margin_mm: fixture["margin_mm"].as_u64().unwrap() as u32,
                rx_number: meta["rx_number"].as_i64().map(|number| number as i32),
                issued_at: meta["issued_at"].as_str().map(str::to_owned),
                mode,
                title: "Prueba".to_owned(),
            };
            let bytes = render(&pdf_input).unwrap();
            if let Some(directory) = std::env::var_os("PDF_FIDELITY_OUTPUT_DIR") {
                std::fs::write(std::path::Path::new(&directory).join(name), &bytes).unwrap();
            }
            let parsed = PdfDocument::parse(&bytes, &Default::default(), &mut Vec::new()).unwrap();
            assert_eq!(
                parsed.pages.len(),
                fixture["expected_pages"].as_u64().unwrap() as usize,
                "fixture {name}"
            );
            for page in &parsed.pages {
                let position = page
                    .ops
                    .iter()
                    .filter_map(|op| match op {
                        Op::SetTextMatrix { matrix } => Some(matrix.as_array()),
                        _ => None,
                    })
                    .last()
                    .unwrap();
                let page_width = if fixture["expected_orientation"] == "landscape" {
                    297.0
                } else {
                    210.0
                };
                let x = position[4] / PT_PER_MM;
                assert!(x > page_width - 50.0 && x < page_width - 5.0);
                assert!((position[5] / PT_PER_MM - 2.0).abs() < 0.1);
            }
            let text = parsed
                .pages
                .iter()
                .flat_map(|page| page.extract_text(&parsed.resources))
                .collect::<Vec<_>>()
                .join(" ");
            let patient_name = fixture["variables"]["patient.name"].as_str().unwrap();
            assert!(text.contains(patient_name.split_whitespace().next().unwrap()));
            if draft_copy {
                assert!(text.contains("BORRADOR — NO EMITIDO"));
            }
            let mut document = parse_document(&pdf_input.doc_json).unwrap();
            document.letterhead.logo_asset_id = Some("synthetic-png".to_owned());
            document.images.push(ImageSlot {
                asset_id: Some("synthetic-jpeg".to_owned()),
                caption: "Imagen de prueba".to_owned(),
            });
            let mut with_images = pdf_input.clone();
            with_images.doc_json = serde_json::to_string(&document).unwrap();
            with_images.assets = vec![
                (
                    "synthetic-png".to_owned(),
                    base64::engine::general_purpose::STANDARD
                        .decode(SYNTHETIC_PNG)
                        .unwrap(),
                ),
                (
                    "synthetic-jpeg".to_owned(),
                    base64::engine::general_purpose::STANDARD
                        .decode(SYNTHETIC_JPEG)
                        .unwrap(),
                ),
            ];
            for (suffix, mode) in [
                (
                    "final",
                    RenderMode::Final {
                        code: "opaque-test-code".to_owned(),
                        verify_url: "https://example.test/verify/opaque-test-code".to_owned(),
                    },
                ),
                ("draft", RenderMode::Draft),
            ] {
                with_images.mode = mode;
                let bytes = render(&with_images).unwrap();
                if let Some(directory) = std::env::var_os("PDF_FIDELITY_OUTPUT_DIR") {
                    let image_name =
                        format!("{}-images-{suffix}.pdf", name.trim_end_matches(".pdf"));
                    std::fs::write(std::path::Path::new(&directory).join(image_name), &bytes)
                        .unwrap();
                }
                let parsed =
                    PdfDocument::parse(&bytes, &Default::default(), &mut Vec::new()).unwrap();
                if suffix == "final" {
                    assert!(parsed.resources.xobjects.map.len() >= 3);
                } else {
                    assert!(parsed.resources.xobjects.map.is_empty());
                }
            }
        }
    }
    #[test]
    fn pdf_fidelity_oversized_medication_row_exports_complete_pdf() {
        let document = TemplateDocument::default();
        let mut pdf_input = input(&document, RenderMode::Draft);
        pdf_input.medications = vec![MedicationBlock {
            name: "Medicamento sintético continuidad".to_owned(),
            dose: (0..160)
                .map(|index| format!("dosis{index:03}"))
                .collect::<Vec<_>>()
                .join("\n"),
            ..Default::default()
        }];
        let bytes = render(&pdf_input).unwrap();
        if let Some(directory) = std::env::var_os("PDF_FIDELITY_OUTPUT_DIR") {
            std::fs::write(
                std::path::Path::new(&directory).join("oversized-row.pdf"),
                &bytes,
            )
            .unwrap();
        }
        let parsed = PdfDocument::parse(&bytes, &Default::default(), &mut Vec::new()).unwrap();
        assert!(parsed.pages.len() > 1);
        let text = parsed
            .pages
            .iter()
            .flat_map(|page| page.extract_text(&parsed.resources))
            .collect::<Vec<_>>()
            .join(" ");
        for index in 0..160 {
            assert_eq!(text.matches(&format!("dosis{index:03}")).count(), 1);
        }
    }

    #[test]
    fn pdf_fidelity_asymmetric_landscape_preserves_long_text_in_pdf() {
        use crate::forms::{Orientation, Panel, Section};

        let mut document = TemplateDocument::default();
        document.page.orientation = Orientation::Landscape;
        document.page.panel_count = 2;
        let word = "ñ".repeat(4000);
        let lines = (0..160).map(|i| format!("línea{i:03}")).collect::<Vec<_>>();
        document.panels = [format!("{}\n{word}", lines.join("\n")), "único".into()]
            .into_iter()
            .map(|text| Panel {
                title: String::new(),
                sections: vec![Section::FreeText {
                    title: String::new(),
                    text,
                }],
            })
            .collect();
        let regular = ParsedFont::from_bytes(FONT_REGULAR_BYTES, 0, &mut Vec::new()).unwrap();
        let meta = DocumentMeta {
            draft_copy: true,
            ..Default::default()
        };
        let layout = paginate_document(&document, &[], 15, &[], &meta).unwrap();
        for page in &layout.pages {
            for panel in &page.panels {
                for block in &panel.blocks {
                    if let LayoutBlock::Text { lines, size_pt, .. } = block {
                        for line in lines {
                            assert!(text_width_mm(&regular, *size_pt, line) <= panel.width_mm);
                        }
                    }
                }
            }
        }
        let bytes = render(&input(&document, RenderMode::Draft)).unwrap();
        if let Some(directory) = std::env::var_os("PDF_FIDELITY_OUTPUT_DIR") {
            std::fs::write(
                std::path::Path::new(&directory).join("long-text.pdf"),
                &bytes,
            )
            .unwrap();
        }
        let pdf = PdfDocument::parse(&bytes, &Default::default(), &mut Vec::new()).unwrap();
        assert!(pdf.pages.len() > 1);
        let text = pdf
            .pages
            .iter()
            .flat_map(|page| page.extract_text(&pdf.resources))
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(text.matches("único").count(), 1);
        assert_eq!(text.matches('ñ').count(), 4000);
        let actual: Vec<_> = text
            .split_whitespace()
            .filter(|s| s.starts_with("línea"))
            .collect();
        assert_eq!(actual, lines);
    }

    #[test]
    fn pdf_fidelity_empty_values_do_not_invent_sample_identity() {
        let document = TemplateDocument::default();
        let bytes = render(&input(&document, RenderMode::Draft)).unwrap();
        let parsed = PdfDocument::parse(&bytes, &Default::default(), &mut Vec::new()).unwrap();
        let text = parsed
            .pages
            .iter()
            .flat_map(|page| page.extract_text(&parsed.resources))
            .collect::<Vec<_>>()
            .join(" ");
        assert!(text.contains("Paciente:"));
        assert!(!text.contains("María Fernanda Ruiz"));
        assert!(!text.contains("Dr. Carlos Pérez"));
    }

    #[test]
    fn pdf_fidelity_optional_contact_stays_blank_without_sample_values() {
        use crate::forms::{Panel, Section};

        let mut document = TemplateDocument::default();
        document.panels = vec![Panel {
            title: String::new(),
            sections: vec![Section::FreeText {
                title: String::new(),
                text: "Inicio[{{doctor.contact}}]Fin".into(),
            }],
        }];
        let mut issued = input(&document, RenderMode::Final {
            code: "opaque".into(),
            verify_url: "https://example.test/verify/opaque".into(),
        });
        issued.values.push(("doctor.contact".into(), String::new()));
        let bytes = render(&issued).unwrap();
        let pdf = PdfDocument::parse(&bytes, &Default::default(), &mut Vec::new()).unwrap();
        assert!(pdf.pages[0].extract_text(&pdf.resources).join(" ").contains("Inicio[]Fin"));
    }

    #[test]
    fn pdf_fidelity_referenced_images_must_exist_and_decode() {
        let mut document = TemplateDocument::default();
        document.images.push(ImageSlot {
            asset_id: Some("image-1".to_owned()),
            caption: String::new(),
        });
        let mut pdf_input = input(
            &document,
            RenderMode::Final {
                code: "opaque".to_owned(),
                verify_url: "https://example.test/verify/opaque".to_owned(),
            },
        );
        assert!(render(&pdf_input).unwrap_err().contains("Falta una imagen"));
        pdf_input.assets.push(("image-1".to_owned(), vec![1, 2, 3]));
        assert!(render(&pdf_input).unwrap_err().contains("leer una imagen"));
        document.images[0].asset_id = None;
        pdf_input.doc_json = serde_json::to_string(&document).unwrap();
        assert!(render(&pdf_input).is_ok());
        document.letterhead.logo_asset_id = Some("logo-1".to_owned());
        pdf_input.doc_json = serde_json::to_string(&document).unwrap();
        assert!(render(&pdf_input).unwrap_err().contains("Falta una imagen"));
    }

    #[test]
    fn pdf_fidelity_final_qr_generation_failure_returns_error() {
        let pdf_input = input(
            &TemplateDocument::default(),
            RenderMode::Final {
                code: "opaque".to_owned(),
                verify_url: "x".repeat(10000),
            },
        );
        assert!(render(&pdf_input).unwrap_err().contains("código QR"));
    }
}
