use std::collections::BTreeMap;

use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::api;
#[cfg(feature = "desktop")]
use crate::desktop_local;
use crate::ui::{
    ActionRow, Button, ButtonVariant, Card, CheckboxField, ErrorText, FileField, FormColumns,
    FormGrid, HintText, SectionCard, SelectField, SyncStatus, TextAreaField, TextField,
};

pub const SCHEMA_VERSION: u32 = 2;

pub const TEMPLATE_VARIABLES: [&str; 24] = [
    "patient.name",
    "patient.national_id",
    "patient.age",
    "patient.age_detail",
    "patient.sex",
    "patient.hcl",
    "patient.allergies",
    "doctor.name",
    "doctor.specialty",
    "doctor.national_id",
    "doctor.license_no",
    "doctor.contact",
    "clinic.name",
    "clinic.address",
    "clinic.phone",
    "prescription.number",
    "prescription.date",
    "prescription.time",
    "prescription.recetario_type",
    "prescription.validity",
    "prescription.diagnosis",
    "prescription.warning_signs",
    "prescription.instructions",
    "medications[]",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateDocument {
    pub schema_version: u32,
    pub page: PageSetup,
    pub letterhead: Letterhead,
    pub panels: Vec<Panel>,
    #[serde(default)]
    pub images: Vec<ImageSlot>,
    #[serde(default)]
    pub medications: Vec<MedicationBlock>,
    #[serde(default)]
    pub diagnosis: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageSetup {
    pub orientation: Orientation,
    pub panel_count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Orientation {
    Portrait,
    Landscape,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Panel {
    pub title: String,
    pub sections: Vec<Section>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Section {
    Letterhead,
    PatientFields {
        fields: Vec<FieldKind>,
    },
    Validity {
        label_1_day: String,
        label_3_days: String,
    },
    Diagnosis {
        show_allergies: bool,
    },
    FreeText {
        title: String,
        text: String,
    },
    MedicationTable {
        style: MedicationTableStyle,
        #[serde(default)]
        header_captions: Vec<String>,
        show_observations: bool,
    },
    IndicationList {
        show_observations: bool,
    },
    WarningSigns,
    Recommendations,
    PrescriberBlock,
    ReceptionBlock,
    SignatureQr,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MedicationTableStyle {
    Full,
    FullWithObservations,
    Compact,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    RecetarioType,
    IssueDate,
    IssueTime,
    PatientNationalId,
    PatientHcl,
    PatientName,
    PatientAge,
    PatientSex,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Letterhead {
    #[serde(default)]
    pub logo_asset_id: Option<String>,
    pub doctor_details: String,
    pub clinic_details: String,
    #[serde(default)]
    pub form_code: Option<String>,
    pub colors: DocumentColors,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentColors {
    pub primary: String,
    pub accent: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageSlot {
    #[serde(default)]
    pub asset_id: Option<String>,
    pub caption: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MedicationBlock {
    pub name: String,
    pub dose: String,
    pub route: String,
    pub frequency: String,
    pub duration: String,
    pub quantity: String,
    #[serde(default)]
    pub quantity_number: Option<i32>,
    pub notes: String,
}

impl Default for TemplateDocument {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            page: PageSetup {
                orientation: Orientation::Portrait,
                panel_count: 1,
            },
            letterhead: Letterhead {
                logo_asset_id: None,
                doctor_details: "Dr. Nombre Apellido\nEspecialidad\nRegistro profesional"
                    .to_owned(),
                clinic_details: "Clínica\nDirección · Teléfono".to_owned(),
                form_code: None,
                colors: DocumentColors {
                    primary: "#0f6e64".to_owned(),
                    accent: "#e8b04b".to_owned(),
                },
            },
            panels: vec![Panel {
                title: String::new(),
                sections: vec![
                    Section::Letterhead,
                    Section::FreeText {
                        title: String::new(),
                        text: "Paciente: {{patient.name}}\nEdad: {{patient.age}}\n\nIndicaciones generales.".to_owned(),
                    },
                    Section::Diagnosis { show_allergies: false },
                    Section::MedicationTable {
                        style: MedicationTableStyle::Compact,
                        header_captions: medication_table_compact_headers(),
                        show_observations: true,
                    },
                    Section::FreeText {
                        title: String::new(),
                        text: "Firma y sello del médico\n{{doctor.name}} · {{doctor.contact}}"
                            .to_owned(),
                    },
                    Section::SignatureQr,
                ],
            }],
            images: Vec::new(),
            medications: vec![MedicationBlock::default()],
            diagnosis: String::new(),
        }
    }
}

pub(crate) fn standard_prescription_version_id(clinic_id: &str) -> String {
    format!("standard-rx-v1:{clinic_id}")
}

#[cfg(any(feature = "server", feature = "desktop"))]
pub(crate) fn standard_prescription_document() -> TemplateDocument {
    TemplateDocument {
        schema_version: 2,
        page: PageSetup {
            orientation: Orientation::Portrait,
            panel_count: 1,
        },
        letterhead: Letterhead {
            logo_asset_id: None,
            doctor_details: "{{doctor.name}}\nRegistro profesional: {{doctor.license_no}}"
                .to_owned(),
            clinic_details: "{{clinic.name}}\n{{clinic.address}} · {{clinic.phone}}".to_owned(),
            form_code: None,
            colors: DocumentColors {
                primary: "#0f6e64".to_owned(),
                accent: "#e8b04b".to_owned(),
            },
        },
        panels: vec![Panel {
            title: "Receta estándar".to_owned(),
            sections: vec![
                Section::Letterhead,
                Section::PatientFields {
                    fields: vec![
                        FieldKind::PatientName,
                        FieldKind::PatientNationalId,
                        FieldKind::PatientAge,
                        FieldKind::IssueDate,
                    ],
                },
                Section::Diagnosis { show_allergies: true },
                Section::MedicationTable {
                    style: MedicationTableStyle::FullWithObservations,
                    header_captions: medication_table_full_headers(),
                    show_observations: true,
                },
                Section::FreeText {
                    title: "Indicaciones".to_owned(),
                    text: "{{prescription.instructions}}".to_owned(),
                },
                Section::WarningSigns,
                Section::SignatureQr,
            ],
        }],
        images: Vec::new(),
        medications: Vec::new(),
        diagnosis: String::new(),
    }
}

#[cfg(feature = "server")]
pub fn hvq_preset_document() -> TemplateDocument {
    TemplateDocument {
        schema_version: SCHEMA_VERSION,
        page: PageSetup {
            orientation: Orientation::Landscape,
            panel_count: 2,
        },
        letterhead: Letterhead {
            logo_asset_id: None,
            doctor_details: "{{doctor.name}}\n{{doctor.specialty}}".to_owned(),
            clinic_details: "{{clinic.name}}\n{{clinic.address}}\nTelf.: {{clinic.phone}}"
                .to_owned(),
            form_code: Some("5-189113".to_owned()),
            colors: DocumentColors {
                primary: "#111111".to_owned(),
                accent: "#111111".to_owned(),
            },
        },
        panels: vec![
            Panel {
                title: "MEDICACIÓN:".to_owned(),
                sections: vec![
                    Section::Letterhead,
                    Section::PatientFields {
                        fields: vec![
                            FieldKind::RecetarioType,
                            FieldKind::IssueDate,
                            FieldKind::IssueTime,
                            FieldKind::PatientNationalId,
                            FieldKind::PatientHcl,
                            FieldKind::PatientName,
                            FieldKind::PatientAge,
                        ],
                    },
                    Section::Validity {
                        label_1_day: "1 DIA".to_owned(),
                        label_3_days: "3 DIAS".to_owned(),
                    },
                    Section::Diagnosis {
                        show_allergies: true,
                    },
                    Section::MedicationTable {
                        style: MedicationTableStyle::Full,
                        header_captions: medication_table_full_headers(),
                        show_observations: false,
                    },
                    Section::ReceptionBlock,
                    Section::PrescriberBlock,
                    Section::SignatureQr,
                ],
            },
            Panel {
                title: "INDICACIONES:".to_owned(),
                sections: vec![
                    Section::Letterhead,
                    Section::PatientFields {
                        fields: vec![
                            FieldKind::RecetarioType,
                            FieldKind::IssueDate,
                            FieldKind::IssueTime,
                            FieldKind::PatientNationalId,
                            FieldKind::PatientHcl,
                            FieldKind::PatientName,
                            FieldKind::PatientAge,
                        ],
                    },
                    Section::Validity {
                        label_1_day: "1 DIA".to_owned(),
                        label_3_days: "3 DIAS".to_owned(),
                    },
                    Section::WarningSigns,
                    Section::Recommendations,
                    Section::IndicationList {
                        show_observations: true,
                    },
                    Section::PrescriberBlock,
                    Section::SignatureQr,
                ],
            },
        ],
        images: Vec::new(),
        medications: Vec::new(),
        diagnosis: String::new(),
    }
}

fn medication_table_full_headers() -> Vec<String> {
    vec![
        "DATOS DEL MEDICAMENTO (DENOMINACIÓN COMÚN INTERNACIONAL (DCI), FORMA FARMACÉUTICA Y CONCENTRACIÓN/DISPOSITIVO MÉDICO (TAMAÑO, CALIBRE, VOLUMEN...))".to_owned(),
        "CANTIDAD (EN NÚMEROS Y LETRAS)".to_owned(),
        "DOSIS / POSOLOGÍA".to_owned(),
        "VÍA DE ADMINISTRACIÓN".to_owned(),
        "FRECUENCIA DE LA ADMINISTRACIÓN".to_owned(),
        "DURACIÓN DEL TRATAMIENTO".to_owned(),
    ]
}

fn medication_table_compact_headers() -> Vec<String> {
    vec![
        "Medicamento".to_owned(),
        "Dosis / Posología".to_owned(),
        "Vía".to_owned(),
        "Frecuencia".to_owned(),
    ]
}

fn indication_list_headers() -> Vec<String> {
    vec![
        "DENOMINACIÓN COMÚN INTERNACIONAL (DCI)-MEDICAMENTO".to_owned(),
        "DOSIS / POSOLOGÍA".to_owned(),
        "VÍA DE ADMINISTRACIÓN".to_owned(),
        "FRECUENCIA DE LA ADMINISTRACIÓN".to_owned(),
    ]
}

fn medication_table_full_weights() -> Vec<f32> {
    vec![0.34, 0.12, 0.15, 0.13, 0.14, 0.12]
}

fn medication_table_compact_weights() -> Vec<f32> {
    vec![0.40, 0.20, 0.18, 0.22]
}

fn indication_list_weights() -> Vec<f32> {
    vec![0.42, 0.20, 0.18, 0.20]
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct TemplateDocumentV1 {
    pub schema_version: u32,
    pub letterhead: Letterhead,
    pub body: String,
    pub footer: String,
    #[serde(default)]
    pub diagnosis: String,
    #[serde(default)]
    pub images: Vec<ImageSlot>,
    #[serde(default)]
    pub medications: Vec<MedicationBlock>,
}

impl From<TemplateDocumentV1> for TemplateDocument {
    fn from(v1: TemplateDocumentV1) -> Self {
        let mut sections: Vec<Section> = vec![
            Section::Letterhead,
            Section::FreeText {
                title: String::new(),
                text: v1.body.clone(),
            },
        ];
        if !v1.diagnosis.trim().is_empty() {
            sections.push(Section::Diagnosis {
                show_allergies: false,
            });
        }
        sections.push(Section::MedicationTable {
            style: MedicationTableStyle::Compact,
            header_captions: medication_table_compact_headers(),
            show_observations: true,
        });
        sections.push(Section::FreeText {
            title: String::new(),
            text: v1.footer.clone(),
        });
        sections.push(Section::SignatureQr);
        let letterhead = Letterhead {
            logo_asset_id: v1.letterhead.logo_asset_id,
            doctor_details: v1.letterhead.doctor_details,
            clinic_details: v1.letterhead.clinic_details,
            form_code: None,
            colors: v1.letterhead.colors,
        };
        Self {
            schema_version: SCHEMA_VERSION,
            page: PageSetup {
                orientation: Orientation::Portrait,
                panel_count: 1,
            },
            letterhead,
            panels: vec![Panel {
                title: String::new(),
                sections,
            }],
            images: v1.images,
            medications: v1.medications,
            diagnosis: v1.diagnosis,
        }
    }
}

pub fn default_document_json() -> String {
    serde_json::to_string(&TemplateDocument::default()).unwrap_or_default()
}

pub fn parse_document(json: &str) -> Result<TemplateDocument, String> {
    if let Ok(v2) = serde_json::from_str::<TemplateDocument>(json) {
        if v2.schema_version == SCHEMA_VERSION {
            validate_document(&v2)?;
            return Ok(v2);
        }
    }
    let v1: TemplateDocumentV1 = serde_json::from_str(json)
        .map_err(|_| "El documento no tiene el formato estructurado esperado.".to_owned())?;
    if v1.schema_version != 1 {
        return Err("La versión del esquema del documento no es compatible.".to_owned());
    }
    let migrated: TemplateDocument = v1.into();
    validate_document(&migrated)?;
    Ok(migrated)
}

pub fn prescription_prefill(
    doc_json: &str,
    variables_spec: &Value,
) -> Result<TemplateDocument, String> {
    let document = parse_document(doc_json)?;
    let keys = variables_spec.as_array().ok_or_else(|| {
        "Las variables de la plantilla no son válidas. Selecciona otra plantilla.".to_owned()
    })?;
    if keys.iter().any(|key| {
        key.as_str()
            .is_none_or(|key| !TEMPLATE_VARIABLES.contains(&key))
    }) {
        return Err(
            "Las variables de la plantilla no son válidas. Selecciona otra plantilla.".to_owned(),
        );
    }
    Ok(document)
}

fn valid_color(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 7 && bytes[0] == b'#' && bytes[1..].iter().all(|byte| byte.is_ascii_hexdigit())
}

fn check_text(value: &str, label: &str, max: usize) -> Result<(), String> {
    if value.chars().count() > max {
        return Err(format!("El campo {label} supera el tamaño permitido."));
    }
    Ok(())
}

fn check_asset_id(value: Option<&str>, label: &str) -> Result<(), String> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(());
    };
    if value.chars().count() > 200 || value.chars().any(char::is_whitespace) {
        return Err(format!(
            "El identificador de imagen de {label} no es válido."
        ));
    }
    Ok(())
}

pub fn validate_document(document: &TemplateDocument) -> Result<(), String> {
    if document.schema_version != SCHEMA_VERSION {
        return Err("La versión del esquema del documento no es compatible.".to_owned());
    }
    if !valid_color(&document.letterhead.colors.primary)
        || !valid_color(&document.letterhead.colors.accent)
    {
        return Err("Los colores deben usar el formato #RRGGBB.".to_owned());
    }
    check_asset_id(document.letterhead.logo_asset_id.as_deref(), "la cabecera")?;
    check_text(
        &document.letterhead.doctor_details,
        "datos del médico",
        4000,
    )?;
    check_text(
        &document.letterhead.clinic_details,
        "datos de la clínica",
        4000,
    )?;
    if let Some(form_code) = document.letterhead.form_code.as_deref() {
        check_text(form_code, "código de formulario", 120)?;
    }
    if document.images.len() > 10 {
        return Err("El documento admite como máximo 10 imágenes.".to_owned());
    }
    for image in &document.images {
        check_asset_id(image.asset_id.as_deref(), "la imagen")?;
        check_text(&image.caption, "leyenda de imagen", 500)?;
    }
    if document.medications.len() > 50 {
        return Err("El documento admite como máximo 50 medicamentos.".to_owned());
    }
    for medication in &document.medications {
        check_text(&medication.name, "medicamento", 500)?;
        check_text(&medication.dose, "dosis", 500)?;
        check_text(&medication.route, "vía", 500)?;
        check_text(&medication.frequency, "frecuencia", 500)?;
        check_text(&medication.duration, "duración", 500)?;
        check_text(&medication.quantity, "cantidad", 500)?;
        check_text(&medication.notes, "notas del medicamento", 1000)?;
    }
    if document.page.panel_count < 1 || document.page.panel_count > 2 {
        return Err("El número de paneles debe ser 1 o 2.".to_owned());
    }
    if document.panels.len() != document.page.panel_count as usize {
        return Err("El número de paneles no coincide con la configuración.".to_owned());
    }
    match document.page.orientation {
        Orientation::Portrait if document.page.panel_count != 1 => {
            return Err("La orientación y el número de paneles no coinciden.".to_owned());
        }
        Orientation::Landscape if document.page.panel_count != 2 => {
            return Err("La orientación y el número de paneles no coinciden.".to_owned());
        }
        _ => {}
    }
    for panel in &document.panels {
        if panel.sections.len() > 12 {
            return Err("Cada panel admite como máximo 12 secciones.".to_owned());
        }
        for section in &panel.sections {
            match section {
                Section::FreeText { title, text } => {
                    check_text(title, "título de sección", 120)?;
                    check_text(text, "texto de sección", 40000)?;
                }
                Section::Validity {
                    label_1_day,
                    label_3_days,
                } => {
                    check_text(label_1_day, "etiqueta de vigencia", 120)?;
                    check_text(label_3_days, "etiqueta de vigencia", 120)?;
                }
                Section::MedicationTable {
                    style,
                    header_captions,
                    ..
                } => {
                    let expected = match style {
                        MedicationTableStyle::Full | MedicationTableStyle::FullWithObservations => 6,
                        MedicationTableStyle::Compact => 4,
                    };
                    if header_captions.len() != expected {
                        return Err("El número de columnas de la tabla no es válido.".to_owned());
                    }
                    for caption in header_captions {
                        check_text(caption, "encabezado de tabla", 500)?;
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}

pub fn variable_label(key: &str) -> &'static str {
    match key {
        "patient.name" => "Nombre del paciente",
        "patient.national_id" => "Cédula del paciente",
        "patient.age" => "Edad del paciente",
        "patient.age_detail" => "Edad detallada",
        "patient.sex" => "Sexo del paciente",
        "patient.hcl" => "Historia clínica (HCL)",
        "patient.allergies" => "Alergias del paciente",
        "doctor.name" => "Nombre del médico",
        "doctor.specialty" => "Especialidad del médico",
        "doctor.national_id" => "Cédula del médico",
        "doctor.license_no" => "Registro profesional (ACCESS)",
        "doctor.contact" => "Contacto del médico",
        "clinic.name" => "Nombre de la clínica",
        "clinic.address" => "Dirección de la clínica",
        "clinic.phone" => "Teléfono de la clínica",
        "prescription.number" => "Número de receta",
        "prescription.date" => "Fecha de la receta",
        "prescription.time" => "Hora de emisión",
        "prescription.recetario_type" => "Tipo de recetario",
        "prescription.validity" => "Vigencia",
        "prescription.diagnosis" => "Diagnóstico",
        "prescription.warning_signs" => "Signos de alarma",
        "prescription.instructions" => "Recomendaciones no farmacológicas",
        "medications[]" => "Medicamentos",
        _ => "Variable",
    }
}

pub fn sample_values() -> Vec<(String, String)> {
    vec![
        ("patient.name".to_owned(), "María Fernanda Ruiz".to_owned()),
        ("patient.national_id".to_owned(), "0102030405".to_owned()),
        ("patient.age".to_owned(), "35 años".to_owned()),
        ("patient.age_detail".to_owned(), "35a 2m 10d".to_owned()),
        ("patient.sex".to_owned(), "Femenino".to_owned()),
        ("patient.hcl".to_owned(), "722846-774928".to_owned()),
        ("patient.allergies".to_owned(), "Penicilina".to_owned()),
        ("doctor.name".to_owned(), "Dr. Carlos Pérez".to_owned()),
        ("doctor.specialty".to_owned(), "Medicina General".to_owned()),
        ("doctor.national_id".to_owned(), "0912345678".to_owned()),
        ("doctor.license_no".to_owned(), "1803693264".to_owned()),
        (
            "doctor.contact".to_owned(),
            "099 999 9999 · dr.perez@example.com".to_owned(),
        ),
        ("clinic.name".to_owned(), "Clínica Sanus".to_owned()),
        (
            "clinic.address".to_owned(),
            "Av. Amazonas 123, Quito".to_owned(),
        ),
        ("clinic.phone".to_owned(), "+593 2 555 1234".to_owned()),
        ("prescription.number".to_owned(), "000123".to_owned()),
        ("prescription.date".to_owned(), "12-11-2026".to_owned()),
        ("prescription.time".to_owned(), "13:19".to_owned()),
        (
            "prescription.recetario_type".to_owned(),
            "AMBULATORIO".to_owned(),
        ),
        ("prescription.validity".to_owned(), "3 DIAS".to_owned()),
        (
            "prescription.diagnosis".to_owned(),
            "Diagnóstico de ejemplo".to_owned(),
        ),
        (
            "prescription.warning_signs".to_owned(),
            "Fiebre mayor a 38.5 °C".to_owned(),
        ),
        (
            "prescription.instructions".to_owned(),
            "Reposo e hidratación".to_owned(),
        ),
        (
            "medications[]".to_owned(),
            "Ver tabla de medicamentos".to_owned(),
        ),
    ]
}

pub fn sample_medications() -> Vec<MedicationBlock> {
    vec![
        MedicationBlock {
            name: "Betametasona + Ácido Fusídico (Fusimed B)".to_owned(),
            dose: "1 aplicaciones".to_owned(),
            route: "vía tópica".to_owned(),
            frequency: "cada 12 horas".to_owned(),
            duration: "30 días".to_owned(),
            quantity: "1".to_owned(),
            quantity_number: Some(1),
            notes: "Aplicar poca cantidad en el area afectada 8am y 8pm".to_owned(),
        },
        MedicationBlock {
            name: "Glicolic H Loción".to_owned(),
            dose: "1 aplicaciones".to_owned(),
            route: "vía tópica".to_owned(),
            frequency: "cada 24 horas".to_owned(),
            duration: "30 días".to_owned(),
            quantity: "1".to_owned(),
            quantity_number: Some(1),
            notes: "Aplicar en la mancha del rostro todas las noches".to_owned(),
        },
        MedicationBlock {
            name: "Prednisona 20mg / sólido oral / tabletas (Pharmab)".to_owned(),
            dose: "20 miligramos".to_owned(),
            route: "vía oral".to_owned(),
            frequency: "cada 12 horas".to_owned(),
            duration: "30 días".to_owned(),
            quantity: "40".to_owned(),
            quantity_number: Some(40),
            notes: "2 TABLETAS JUNTAS 7AM DESPUES DEL DESAYUNO 5 DIAS, LUEGO 1 1/2 TABLETAS LUEGO SOLO 1 TABLETA POR 5 DIAS LUEGO MANTENER TRES VECES".to_owned(),
        },
        MedicationBlock {
            name: "Gluconato de Zinc 50mg".to_owned(),
            dose: "1 tableta".to_owned(),
            route: "vía oral".to_owned(),
            frequency: "cada 24 horas".to_owned(),
            duration: "90 días".to_owned(),
            quantity: "90".to_owned(),
            quantity_number: Some(90),
            notes: "1 tableta despues de la merienda".to_owned(),
        },
    ]
}

pub fn resolve_text(template: &str, values: &[(String, String)]) -> (String, Vec<String>) {
    resolve_text_with(template, |key| lookup_value(values, key))
}

fn lookup_value<'a>(values: &'a [(String, String)], key: &str) -> Option<&'a str> {
    values
        .iter()
        .rev()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
}

fn resolve_text_with<'a>(
    template: &str,
    lookup: impl Fn(&str) -> Option<&'a str>,
) -> (String, Vec<String>) {
    let mut output = String::new();
    let mut warnings = Vec::new();
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        output.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        match after.find("}}") {
            Some(end) => {
                let key = after[..end].trim();
                if TEMPLATE_VARIABLES.contains(&key) {
                    match lookup(key) {
                        Some(value) => output.push_str(value),
                        None => output.push_str("(dato no disponible)"),
                    }
                } else {
                    output.push_str("(variable no válida)");
                    warnings.push(key.to_owned());
                }
                rest = &after[end + 2..];
            }
            None => {
                output.push_str("(variable no válida)");
                rest = "";
            }
        }
    }
    output.push_str(rest);
    (output, warnings)
}

pub fn document_warnings(document: &TemplateDocument) -> Vec<String> {
    let values = sample_values();
    let mut warnings = Vec::new();
    warnings.extend(resolve_text(&document.letterhead.doctor_details, &values).1);
    warnings.extend(resolve_text(&document.letterhead.clinic_details, &values).1);
    for panel in &document.panels {
        if !panel.title.trim().is_empty() {
            warnings.extend(resolve_text(&panel.title, &values).1);
        }
        for section in &panel.sections {
            match section {
                Section::FreeText { title, text } => {
                    warnings.extend(resolve_text(title, &values).1);
                    warnings.extend(resolve_text(text, &values).1);
                }
                Section::Validity {
                    label_1_day,
                    label_3_days,
                } => {
                    warnings.extend(resolve_text(label_1_day, &values).1);
                    warnings.extend(resolve_text(label_3_days, &values).1);
                }
                Section::PrescriberBlock => {
                    warnings.extend(resolve_text(PRESCRIBER_TEMPLATE, &values).1);
                }
                Section::ReceptionBlock => {}
                _ => {}
            }
        }
    }
    warnings.sort();
    warnings.dedup();
    warnings
}

pub fn medication_line(medication: &MedicationBlock) -> Option<String> {
    if medication.name.trim().is_empty() && medication.dose.trim().is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    for field in [
        &medication.name,
        &medication.dose,
        &medication.route,
        &medication.frequency,
        &medication.duration,
        &medication.quantity,
        &medication.notes,
    ] {
        if !field.trim().is_empty() {
            parts.push(field.trim());
        }
    }
    Some(format!("• {}", parts.join(" · ")))
}

fn wrap_preserving_text(text: &str, limit: f32, advance: impl Fn(char) -> f32) -> Vec<String> {
    let mut lines = Vec::new();
    for raw in text.split('\n') {
        let mut line = String::new();
        let mut used = 0.0;
        for ch in raw.chars() {
            let width = advance(ch);
            if !line.is_empty() && used + width > limit {
                let split = line
                    .char_indices()
                    .rev()
                    .find(|(_, ch)| ch.is_whitespace())
                    .map(|(index, ch)| index + ch.len_utf8())
                    .unwrap_or(line.len());
                let rest = line.split_off(split);
                lines.push(line);
                line = rest;
                used = line.chars().map(&advance).sum();
                if !line.is_empty() && used + width > limit {
                    lines.push(std::mem::take(&mut line));
                    used = 0.0;
                }
            }
            line.push(ch);
            used += width;
        }
        lines.push(line);
    }
    lines
}

pub fn quantity_in_words(n: i32) -> String {
    if !(0..=9999).contains(&n) {
        return n.to_string();
    }
    if n == 0 {
        return "CERO".to_owned();
    }
    let _units = [
        "CERO", "UNO", "DOS", "TRES", "CUATRO", "CINCO", "SEIS", "SIETE", "OCHO", "NUEVE",
    ];
    let _teens = [
        "DIEZ",
        "ONCE",
        "DOCE",
        "TRECE",
        "CATORCE",
        "QUINCE",
        "DIECISEIS",
        "DIECISIETE",
        "DIECIOCHO",
        "DIECINUEVE",
    ];
    let _tens = [
        "",
        "",
        "VEINTE",
        "TREINTA",
        "CUARENTA",
        "CINCUENTA",
        "SESENTA",
        "SETENTA",
        "OCHENTA",
        "NOVENTA",
    ];
    let hundreds = [
        "",
        "CIENTO",
        "DOSCIENTOS",
        "TRESCIENTOS",
        "CUATROCIENTOS",
        "QUINIENTOS",
        "SEISCIENTOS",
        "SETECIENTOS",
        "OCHOCIENTOS",
        "NOVECIENTOS",
    ];

    fn below_hundred(n: i32) -> String {
        let units = [
            "CERO", "UNO", "DOS", "TRES", "CUATRO", "CINCO", "SEIS", "SIETE", "OCHO", "NUEVE",
        ];
        let teens = [
            "DIEZ",
            "ONCE",
            "DOCE",
            "TRECE",
            "CATORCE",
            "QUINCE",
            "DIECISEIS",
            "DIECISIETE",
            "DIECIOCHO",
            "DIECINUEVE",
        ];
        let tens = [
            "",
            "",
            "VEINTE",
            "TREINTA",
            "CUARENTA",
            "CINCUENTA",
            "SESENTA",
            "SETENTA",
            "OCHENTA",
            "NOVENTA",
        ];
        if n < 10 {
            units[n as usize].to_owned()
        } else if n < 20 {
            teens[(n - 10) as usize].to_owned()
        } else if n < 30 {
            if n == 20 {
                "VEINTE".to_owned()
            } else {
                format!("VEINTI{}", units[(n - 20) as usize])
            }
        } else {
            let ten = (n / 10) as usize;
            let unit = (n % 10) as usize;
            if unit == 0 {
                tens[ten].to_owned()
            } else {
                format!("{} Y {}", tens[ten], units[unit])
            }
        }
    }

    let mut result = String::new();
    let thousands = n / 1000;
    let remainder = n % 1000;
    if thousands > 0 {
        if thousands == 1 {
            result.push_str("MIL");
        } else {
            result.push_str(&below_hundred(thousands));
            result.push(' ');
            result.push_str("MIL");
        }
        if remainder > 0 {
            result.push(' ');
        }
    }
    if remainder > 0 {
        if remainder == 100 {
            result.push_str("CIEN");
        } else {
            let h = (remainder / 100) as usize;
            let rest = remainder % 100;
            if h > 0 {
                result.push_str(hundreds[h]);
                if rest > 0 {
                    result.push(' ');
                }
            }
            if rest > 0 {
                result.push_str(&below_hundred(rest));
            }
        }
    }
    result
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DocumentMeta {
    pub verification_code: Option<String>,
    pub rx_number: Option<i32>,
    pub issued_at: Option<String>,
    pub draft_copy: bool,
    pub qr_data_url: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DocumentLayout {
    pub primary: String,
    pub accent: String,
    pub page_width_mm: f32,
    pub page_height_mm: f32,
    pub margin_mm: u32,
    pub pages: Vec<LayoutPage>,
    pub images: Vec<ImageSlot>,
    pub logo: Option<LayoutLogo>,
    pub draft_notice: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LayoutLogo {
    Asset(String),
    Placeholder(&'static str),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LayoutPage {
    pub panels: Vec<LayoutPanel>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LayoutPanel {
    pub x_mm: f32,
    pub width_mm: f32,
    pub has_letterhead: bool,
    pub blocks: Vec<LayoutBlock>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LayoutBlock {
    Text {
        lines: Vec<String>,
        size_pt: f32,
        bold: bool,
        color: TextColor,
        bold_prefix: Option<String>,
    },
    Rule,
    Table {
        header: Vec<String>,
        rows: Vec<TableRow>,
        col_weights: Vec<f32>,
    },
    Image {
        slot_index: usize,
    },
    ImagePlaceholder(&'static str),
    Spacer {
        height_mm: f32,
    },
    Qr {
        label: Option<&'static str>,
    },
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TableRow {
    pub cells: Vec<String>,
    pub span_all: bool,
    pub bold: bool,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TextColor {
    Primary,
    Accent,
    Ink,
    Muted,
}

const PRESCRIBER_TEMPLATE: &str = "APELLIDOS Y NOMBRES: {{doctor.name}}\nNÚMERO DE REGISTRO(ACCESS): {{doctor.license_no}}\nNÚMERO DE CONTACTO-PRESCRIPTOR: {{doctor.contact}}";

pub(crate) const TABLE_HEADER_SIZE: f32 = 6.5;
pub(crate) const TABLE_BODY_SIZE: f32 = 7.0;
pub(crate) const TEXT_LINE_MM_PER_PT: f32 = 0.52;

pub(crate) fn wrap_table_text(text: &str, width_mm: f32, size_pt: f32) -> Vec<String> {
    wrap_text(text, width_mm - 2.0, size_pt)
}

fn wrap_text(text: &str, width_mm: f32, size_pt: f32) -> Vec<String> {
    fn advance(ch: char) -> f32 {
        match ch {
            ' ' => 0.32,
            'i' | 'j' | 'l' | 'I' => 0.45,
            'W' | '@' | '%' => 1.1,
            'M' | 'm' | 'w' => 1.0,
            'á' | 'é' | 'í' | 'ó' | 'ú' | 'ü' | 'ñ' => 0.72,
            'A'..='Z' => 0.85,
            'a'..='z' => 0.72,
            '0'..='9' => 0.65,
            ch if ch.is_ascii() => 0.7,
            _ => 1.2,
        }
    }
    let limit = (width_mm * 2.834_646 / size_pt - 0.1).max(0.1);
    wrap_preserving_text(text, limit, advance)
}

fn text_block(lines: Vec<String>, size_pt: f32, bold: bool, color: TextColor) -> LayoutBlock {
    LayoutBlock::Text {
        lines,
        size_pt,
        bold,
        color,
        bold_prefix: None,
    }
}

fn text_block_prefix(
    lines: Vec<String>,
    size_pt: f32,
    color: TextColor,
    prefix: String,
) -> LayoutBlock {
    LayoutBlock::Text {
        lines,
        size_pt,
        bold: false,
        color,
        bold_prefix: Some(prefix),
    }
}

fn block_height(block: &LayoutBlock, width_mm: f32) -> f32 {
    match block {
        LayoutBlock::Text { lines, size_pt, .. } => {
            lines.len() as f32 * size_pt * TEXT_LINE_MM_PER_PT
        }
        LayoutBlock::Rule => 2.0,
        LayoutBlock::Table {
            header,
            rows,
            col_weights,
        } => {
            let cell_widths: Vec<f32> =
                col_weights.iter().map(|weight| width_mm * weight).collect();
            let header_height = header
                .iter()
                .enumerate()
                .map(|(index, caption)| {
                    let cell_width = cell_widths.get(index).copied().unwrap_or(width_mm);
                    let lines =
                        wrap_table_text(caption, cell_width, TABLE_HEADER_SIZE).len() as f32;
                    lines * TABLE_HEADER_SIZE * 0.4 + 1.5
                })
                .fold(0.0, f32::max)
                .max(5.0);
            let body_height: f32 = rows
                .iter()
                .map(|row| {
                    if row.span_all {
                        let lines = wrap_table_text(&row.cells.join(" "), width_mm, TABLE_BODY_SIZE)
                            .len() as f32;
                        lines * TABLE_BODY_SIZE * 0.4 + 1.5
                    } else {
                        row.cells
                            .iter()
                            .enumerate()
                            .map(|(index, cell)| {
                                let cell_width =
                                    cell_widths.get(index).copied().unwrap_or(width_mm);
                                let lines =
                                    wrap_table_text(cell, cell_width, TABLE_BODY_SIZE).len() as f32;
                                lines * TABLE_BODY_SIZE * 0.4 + 1.5
                            })
                            .fold(0.0, f32::max)
                            .max(5.0)
                    }
                })
                .sum();
            header_height + body_height
        }
        LayoutBlock::Image { .. } | LayoutBlock::ImagePlaceholder(_) => 29.0,
        LayoutBlock::Spacer { height_mm } => *height_mm,
        LayoutBlock::Qr { .. } => 20.0,
    }
}

fn field_label(kind: &FieldKind) -> &'static str {
    match kind {
        FieldKind::RecetarioType => "RECETARIO:",
        FieldKind::IssueDate => "FECHA:",
        FieldKind::IssueTime => "HORA:",
        FieldKind::PatientNationalId => "CI:",
        FieldKind::PatientHcl => "HCL:",
        FieldKind::PatientName => "APELLIDOS Y NOMBRES:",
        FieldKind::PatientAge => "EDAD:",
        FieldKind::PatientSex => "SEXO:",
    }
}

fn field_variable(kind: &FieldKind) -> &'static str {
    match kind {
        FieldKind::RecetarioType => "prescription.recetario_type",
        FieldKind::IssueDate => "prescription.date",
        FieldKind::IssueTime => "prescription.time",
        FieldKind::PatientNationalId => "patient.national_id",
        FieldKind::PatientHcl => "patient.hcl",
        FieldKind::PatientName => "patient.name",
        FieldKind::PatientAge => "patient.age_detail",
        FieldKind::PatientSex => "patient.sex",
    }
}

struct LayoutValues<'a> {
    entries: &'a [(String, String)],
    draft_copy: bool,
}

fn resolve(template: &str, values: &LayoutValues<'_>) -> String {
    resolve_text_with(template, |key| {
        if values.draft_copy
            && matches!(
                key,
                "prescription.number" | "prescription.date" | "prescription.time"
            )
        {
            Some("")
        } else {
            lookup_value(values.entries, key)
        }
    })
    .0
}

fn make_letterhead_blocks(
    document: &TemplateDocument,
    values: &LayoutValues<'_>,
    width_mm: f32,
) -> Vec<LayoutBlock> {
    let mut blocks = Vec::new();
    let doctor = resolve(&document.letterhead.doctor_details, values);
    let clinic = resolve(&document.letterhead.clinic_details, values);
    let text_width = if document.letterhead.logo_asset_id.is_some() {
        width_mm - 20.0
    } else {
        width_mm
    };
    let doctor_lines = wrap_text(&doctor, text_width, 13.0);
    let mut clinic_lines = wrap_text(&clinic, text_width, 8.0);
    if let Some(form_code) = document.letterhead.form_code.as_deref() {
        clinic_lines.extend(wrap_text(&format!("Código: {form_code}"), text_width, 8.0));
    }
    blocks.push(text_block(doctor_lines, 13.0, true, TextColor::Primary));
    blocks.push(text_block(clinic_lines, 8.0, false, TextColor::Muted));
    if document.letterhead.logo_asset_id.is_some() {
        let used: f32 = blocks
            .iter()
            .map(|block| block_height(block, width_mm))
            .sum();
        if used < 18.0 {
            blocks.push(LayoutBlock::Spacer {
                height_mm: 18.0 - used,
            });
        }
    }
    blocks.push(LayoutBlock::Rule);
    blocks
}

fn make_patient_fields_blocks(
    fields: &[FieldKind],
    values: &LayoutValues<'_>,
    width_mm: f32,
) -> Vec<LayoutBlock> {
    fields
        .chunks(2)
        .map(|pair| {
            let line = pair
                .iter()
                .map(|field| {
                    let value = resolve(&format!("{{{{{}}}}}", field_variable(field)), values);
                    format!("{} {value}", field_label(field))
                })
                .collect::<Vec<_>>()
                .join("    ");
            text_block_prefix(
                wrap_text(&line, width_mm, 8.5),
                8.5,
                TextColor::Ink,
                field_label(&pair[0]).to_owned(),
            )
        })
        .collect()
}

fn make_validity_block(
    label_1_day: &str,
    label_3_days: &str,
    values: &LayoutValues<'_>,
    width_mm: f32,
) -> LayoutBlock {
    let validity = values
        .entries
        .iter()
        .find(|(key, _)| key == "prescription.validity")
        .map(|(_, value)| value.as_str())
        .unwrap_or("");
    let check_1 = if validity == label_1_day {
        "[X]"
    } else {
        "[ ]"
    };
    let check_3 = if validity == label_3_days {
        "[X]"
    } else {
        "[ ]"
    };
    let line = format!("VIGENCIA: {check_1} {label_1_day}  {check_3} {label_3_days}");
    text_block_prefix(
        wrap_text(&line, width_mm, 8.5),
        8.5,
        TextColor::Ink,
        "VIGENCIA: ".to_owned(),
    )
}

fn quantity_cell(medication: &MedicationBlock) -> String {
    match medication.quantity_number {
        Some(n) => format!("{n} ({})", quantity_in_words(n)),
        None if !medication.quantity.trim().is_empty() => medication.quantity.clone(),
        None => String::new(),
    }
}

fn make_medication_table_full(
    header: &[String],
    show_observations: bool,
    medications: &[MedicationBlock],
) -> Option<LayoutBlock> {
    if medications.is_empty() {
        return None;
    }
    let mut rows: Vec<TableRow> = Vec::new();
    for medication in medications {
        if medication.name.trim().is_empty() {
            continue;
        }
        rows.push(TableRow {
            cells: vec![
                medication.name.clone(),
                quantity_cell(medication),
                medication.dose.clone(),
                medication.route.clone(),
                medication.frequency.clone(),
                medication.duration.clone(),
            ],
            span_all: false,
            bold: false,
        });
        if show_observations && !medication.notes.trim().is_empty() {
            rows.push(TableRow {
                cells: vec![format!("Observación: {}", medication.notes)],
                span_all: true,
                bold: false,
            });
        }
    }
    if rows.is_empty() {
        return None;
    }
    Some(LayoutBlock::Table {
        header: header.to_vec(),
        rows,
        col_weights: medication_table_full_weights(),
    })
}

fn make_medication_table_compact(
    header: &[String],
    show_observations: bool,
    medications: &[MedicationBlock],
) -> Option<LayoutBlock> {
    if medications.is_empty() {
        return None;
    }
    let mut rows: Vec<TableRow> = Vec::new();
    for medication in medications {
        if medication.name.trim().is_empty() {
            continue;
        }
        rows.push(TableRow {
            cells: vec![
                medication.name.clone(),
                medication.dose.clone(),
                medication.route.clone(),
                medication.frequency.clone(),
            ],
            span_all: false,
            bold: false,
        });
        if show_observations && !medication.notes.trim().is_empty() {
            rows.push(TableRow {
                cells: vec![format!("Observación: {}", medication.notes)],
                span_all: true,
                bold: false,
            });
        }
    }
    if rows.is_empty() {
        return None;
    }
    Some(LayoutBlock::Table {
        header: header.to_vec(),
        rows,
        col_weights: medication_table_compact_weights(),
    })
}

fn make_indication_list(
    show_observations: bool,
    medications: &[MedicationBlock],
) -> Option<LayoutBlock> {
    if medications.is_empty() {
        return None;
    }
    let mut rows: Vec<TableRow> = Vec::new();
    for (position, medication) in medications.iter().enumerate() {
        if medication.name.trim().is_empty() {
            continue;
        }
        rows.push(TableRow {
            cells: vec![
                format!("{}) {}", position + 1, medication.name),
                medication.dose.clone(),
                medication.route.clone(),
                medication.frequency.clone(),
            ],
            span_all: false,
            bold: false,
        });
        if show_observations && !medication.notes.trim().is_empty() {
            rows.push(TableRow {
                cells: vec![format!("Observación: {}", medication.notes)],
                span_all: true,
                bold: false,
            });
        }
    }
    if rows.is_empty() {
        return None;
    }
    Some(LayoutBlock::Table {
        header: indication_list_headers(),
        rows,
        col_weights: indication_list_weights(),
    })
}

fn make_section_blocks(
    section: &Section,
    document: &TemplateDocument,
    values: &LayoutValues<'_>,
    width_mm: f32,
    medications: &[MedicationBlock],
) -> Vec<LayoutBlock> {
    match section {
        Section::Letterhead => make_letterhead_blocks(document, values, width_mm),
        Section::PatientFields { fields } => make_patient_fields_blocks(fields, values, width_mm),
        Section::Validity {
            label_1_day,
            label_3_days,
        } => vec![make_validity_block(
            label_1_day,
            label_3_days,
            values,
            width_mm,
        )],
        Section::Diagnosis { show_allergies } => {
            let mut blocks = Vec::new();
            let diagnosis = resolve("{{prescription.diagnosis}}", values);
            blocks.push(text_block(
                vec!["DIAGNÓSTICO:".to_owned()],
                8.5,
                true,
                TextColor::Ink,
            ));
            blocks.push(text_block(
                wrap_text(&diagnosis, width_mm, 8.5),
                8.5,
                false,
                TextColor::Ink,
            ));
            if *show_allergies {
                let allergies = resolve("{{patient.allergies}}", values);
                blocks.push(text_block(
                    vec!["ALERGIAS:".to_owned()],
                    8.5,
                    true,
                    TextColor::Ink,
                ));
                blocks.push(text_block(
                    wrap_text(&allergies, width_mm, 8.5),
                    8.5,
                    false,
                    TextColor::Ink,
                ));
            }
            blocks
        }
        Section::FreeText { title, text } => {
            let mut blocks = Vec::new();
            let resolved_title = resolve(title, values);
            if !resolved_title.trim().is_empty() {
                blocks.push(text_block(
                    wrap_text(&resolved_title, width_mm, 9.0),
                    9.0,
                    true,
                    TextColor::Primary,
                ));
            }
            let resolved_text = resolve(text, values);
            if !resolved_text.is_empty() {
                blocks.push(text_block(
                    wrap_text(&resolved_text, width_mm, 9.0),
                    9.0,
                    false,
                    TextColor::Ink,
                ));
            }
            blocks
        }
        Section::MedicationTable {
            style,
            header_captions,
            show_observations,
        } => {
            let block = match style {
                MedicationTableStyle::Full | MedicationTableStyle::FullWithObservations => {
                    make_medication_table_full(
                        header_captions,
                        *style == MedicationTableStyle::FullWithObservations && *show_observations,
                        medications,
                    )
                }
                MedicationTableStyle::Compact => {
                    make_medication_table_compact(header_captions, *show_observations, medications)
                }
            };
            block.into_iter().collect()
        }
        Section::IndicationList { show_observations } => {
            make_indication_list(*show_observations, medications)
                .into_iter()
                .collect()
        }
        Section::WarningSigns => {
            let value = resolve("{{prescription.warning_signs}}", values);
            vec![
                text_block(
                    vec!["SIGNOS DE ALARMA:".to_owned()],
                    8.5,
                    true,
                    TextColor::Ink,
                ),
                text_block(wrap_text(&value, width_mm, 8.5), 8.5, false, TextColor::Ink),
            ]
        }
        Section::Recommendations => {
            let value = resolve("{{prescription.instructions}}", values);
            vec![
                text_block(
                    vec!["RECOMENDACIONES NO FARMACOLÓGICAS:".to_owned()],
                    8.5,
                    true,
                    TextColor::Ink,
                ),
                text_block(wrap_text(&value, width_mm, 8.5), 8.5, false, TextColor::Ink),
            ]
        }
        Section::PrescriberBlock => {
            let mut blocks = Vec::new();
            blocks.push(text_block(
                vec!["DATOS DEL PRESCRIPTOR:".to_owned()],
                8.5,
                true,
                TextColor::Ink,
            ));
            let text = resolve(PRESCRIBER_TEMPLATE, values);
            let lines = wrap_text(&text, width_mm, 8.5);
            for line in lines {
                if line.starts_with("APELLIDOS Y NOMBRES: ") {
                    blocks.push(text_block_prefix(
                        vec![line],
                        8.5,
                        TextColor::Ink,
                        "APELLIDOS Y NOMBRES: ".to_owned(),
                    ));
                } else if line.starts_with("NÚMERO DE REGISTRO(ACCESS): ") {
                    blocks.push(text_block_prefix(
                        vec![line],
                        8.5,
                        TextColor::Ink,
                        "NÚMERO DE REGISTRO(ACCESS): ".to_owned(),
                    ));
                } else if line.starts_with("NÚMERO DE CONTACTO-PRESCRIPTOR: ") {
                    blocks.push(text_block_prefix(
                        vec![line],
                        8.5,
                        TextColor::Ink,
                        "NÚMERO DE CONTACTO-PRESCRIPTOR: ".to_owned(),
                    ));
                } else {
                    blocks.push(text_block(vec![line], 8.5, false, TextColor::Ink));
                }
            }
            blocks.push(text_block_prefix(
                vec!["FIRMA:".to_owned()],
                8.5,
                TextColor::Ink,
                "FIRMA:".to_owned(),
            ));
            blocks.push(LayoutBlock::Spacer { height_mm: 5.0 });
            blocks.push(text_block_prefix(
                vec!["SELLO MÉDICO:".to_owned()],
                8.5,
                TextColor::Ink,
                "SELLO MÉDICO:".to_owned(),
            ));
            blocks.push(LayoutBlock::Spacer { height_mm: 7.0 });
            blocks
        }
        Section::ReceptionBlock => {
            vec![
                text_block(
                    vec!["RECEPCIÓN MEDICACIÓN DEL PACIENTE:".to_owned()],
                    8.5,
                    true,
                    TextColor::Ink,
                ),
                text_block(
                    wrap_table_text("FIRMA: __________________    N° CÉDULA: __________________    PARENTESCO: __________________", width_mm, 8.0),
                    8.0,
                    false,
                    TextColor::Ink,
                ),
            ]
        }
        Section::SignatureQr => vec![LayoutBlock::Rule],
    }
}

fn footer_text(meta: &DocumentMeta) -> Vec<String> {
    let mut lines = Vec::new();
    if !meta.draft_copy {
        if let (Some(number), Some(date)) = (meta.rx_number, meta.issued_at.as_deref()) {
            lines.push(format!("Receta No. {number:06} · {date}"));
        } else if let Some(date) = meta.issued_at.as_deref() {
            lines.push(format!("Fecha de emisión: {date}"));
        }
        if let Some(code) = meta.verification_code.as_deref() {
            lines.push(format!("Código de verificación: {code}"));
        }
    }
    lines.push("Firma: ______________________________".to_owned());
    lines
}

fn make_signature_qr_blocks(meta: &DocumentMeta, width_mm: f32) -> Vec<LayoutBlock> {
    let mut blocks = Vec::new();
    let footer_lines = footer_text(meta)
        .iter()
        .flat_map(|line| wrap_text(line, width_mm, 7.5))
        .collect();
    blocks.push(text_block(footer_lines, 7.5, false, TextColor::Muted));
    blocks.push(LayoutBlock::Qr {
        label: meta.draft_copy.then_some("Código QR"),
    });
    blocks
}

fn is_fixed_section(section: &Section) -> bool {
    matches!(
        section,
        Section::Letterhead | Section::PatientFields { .. } | Section::Validity { .. }
    )
}

fn make_image_blocks(
    document: &TemplateDocument,
    width_mm: f32,
    draft_copy: bool,
) -> Vec<LayoutBlock> {
    let mut blocks = Vec::new();
    for (slot_index, image) in document.images.iter().enumerate() {
        blocks.push(if draft_copy {
            LayoutBlock::ImagePlaceholder("Imagen de la clínica")
        } else {
            LayoutBlock::Image { slot_index }
        });
        if !image.caption.trim().is_empty() {
            blocks.push(text_block(
                wrap_text(&image.caption, width_mm, 8.0),
                8.0,
                false,
                TextColor::Muted,
            ));
        }
    }
    blocks
}

pub fn paginate_document(
    document: &TemplateDocument,
    values: &[(String, String)],
    margin_mm: u32,
    medications: &[MedicationBlock],
    meta: &DocumentMeta,
) -> Result<DocumentLayout, String> {
    let margin = margin_mm.clamp(5, 40);
    let (page_width, page_height, panels_geometry) = match document.page.orientation {
        Orientation::Portrait => {
            let width = 210.0;
            let height = 297.0;
            let panel_width = width - 2.0 * margin as f32;
            (width, height, vec![(margin as f32, panel_width)])
        }
        Orientation::Landscape => {
            let width = 297.0;
            let height = 210.0;
            let gutter = 6.0;
            let panel_width = (width - 2.0 * margin as f32 - gutter) / 2.0;
            (
                width,
                height,
                vec![
                    (margin as f32, panel_width),
                    (margin as f32 + panel_width + gutter, panel_width),
                ],
            )
        }
    };

    let values = LayoutValues {
        entries: values,
        draft_copy: meta.draft_copy,
    };

    let mut all_panel_blocks: Vec<Vec<LayoutBlock>> = Vec::new();
    for (panel_index, (panel, (_x, width))) in document
        .panels
        .iter()
        .zip(panels_geometry.iter())
        .enumerate()
    {
        let mut blocks: Vec<LayoutBlock> = Vec::new();
        let mut table_title_emitted = false;
        for section in &panel.sections {
            let section_blocks =
                make_section_blocks(section, document, &values, *width, medications);
            if matches!(
                section,
                Section::MedicationTable { .. } | Section::IndicationList { .. }
            ) && !panel.title.trim().is_empty()
                && !table_title_emitted
                && !section_blocks.is_empty()
            {
                blocks.push(text_block(
                    wrap_text(&panel.title, *width, 10.0),
                    10.0,
                    true,
                    TextColor::Primary,
                ));
                table_title_emitted = true;
            }
            blocks.extend(section_blocks);
            if matches!(section, Section::Letterhead)
                && !document.images.is_empty()
                && panel_index == 0
            {
                blocks.extend(make_image_blocks(document, *width, meta.draft_copy));
            }
        }
        if !panel.title.trim().is_empty() && !table_title_emitted {
            blocks.push(text_block(
                wrap_text(&panel.title, *width, 10.0),
                10.0,
                true,
                TextColor::Primary,
            ));
        }
        all_panel_blocks.push(blocks);
    }

    let usable_height = page_height - 2.0 * margin as f32;
    let mut pages: Vec<LayoutPage> = Vec::new();
    let mut panel_positions: Vec<usize> = vec![0; all_panel_blocks.len()];
    let force_signature_qr = (meta.draft_copy || meta.verification_code.is_some())
        && !document.panels.iter().any(|panel| {
            panel
                .sections
                .iter()
                .any(|section| matches!(section, Section::SignatureQr))
        });
    let fixed_blocks: Vec<Vec<LayoutBlock>> = document
        .panels
        .iter()
        .zip(panels_geometry.iter())
        .enumerate()
        .map(|(panel_index, (panel, (_, width)))| {
            let mut fixed = Vec::new();
            for section in panel
                .sections
                .iter()
                .take_while(|section| is_fixed_section(section))
            {
                fixed.extend(make_section_blocks(
                    section,
                    document,
                    &values,
                    *width,
                    medications,
                ));
                if matches!(section, Section::Letterhead) && panel_index == 0 {
                    fixed.extend(make_image_blocks(document, *width, meta.draft_copy));
                }
            }
            fixed
        })
        .collect();

    loop {
        let mut panels = Vec::new();
        let mut any_remaining = false;
        for (panel_index, blocks) in all_panel_blocks.iter_mut().enumerate() {
            let (_x, width) = panels_geometry[panel_index];
            let has_signature_qr = (force_signature_qr && panel_index == 0)
                || document.panels[panel_index]
                    .sections
                    .iter()
                    .any(|section| matches!(section, Section::SignatureQr));
            let footer_height = if has_signature_qr {
                let footer_blocks = make_signature_qr_blocks(meta, width);
                let text_height = block_height(&footer_blocks[0], width);
                text_height + if page_width > page_height { 20.0 } else { 27.0 }
            } else {
                0.0
            };
            let limit = usable_height - footer_height;
            let mut page_blocks = if pages.is_empty() {
                Vec::new()
            } else {
                fixed_blocks[panel_index].clone()
            };
            let mut height: f32 = page_blocks
                .iter()
                .map(|block| block_height(block, width))
                .sum();
            let fixed_height: f32 = fixed_blocks[panel_index]
                .iter()
                .map(|block| block_height(block, width))
                .sum();
            if limit < fixed_height {
                return Err("La cabecera y el pie no caben en el área imprimible.".to_owned());
            }
            let mut index = panel_positions[panel_index];
            let mut progressed = false;
            while index < blocks.len() {
                if let LayoutBlock::Table {
                    header,
                    rows,
                    col_weights,
                } = &blocks[index]
                {
                    let mut fragment = LayoutBlock::Table {
                        header: header.clone(),
                        rows: Vec::new(),
                        col_weights: col_weights.clone(),
                    };
                    let mut count = 0;
                    let mut remainder = None;
                    for row in rows {
                        if let LayoutBlock::Table { rows, .. } = &mut fragment {
                            rows.push(row.clone());
                        }
                        if height + block_height(&fragment, width) > limit {
                            if let LayoutBlock::Table { rows, .. } = &mut fragment {
                                rows.pop();
                            }
                            break;
                        }
                        count += 1;
                    }
                    if count == 0 {
                        if progressed {
                            break;
                        }
                        let header_height = block_height(&fragment, width);
                        let available = limit - height - header_height;
                        if available < 5.0 {
                            return Err(
                                "No hay espacio imprimible para continuar la tabla.".to_owned()
                            );
                        }
                        let lines_per_page =
                            ((available - 1.5) / (TABLE_BODY_SIZE * 0.4)).floor() as usize;
                        if lines_per_page == 0 {
                            return Err(
                                "No hay espacio imprimible para continuar la tabla.".to_owned()
                            );
                        }
                        let row = &rows[0];
                        let cells = if row.span_all {
                            vec![row.cells.join(" ")]
                        } else {
                            row.cells.clone()
                        };
                        let mut first_cells = Vec::with_capacity(cells.len());
                        let mut remaining_cells = Vec::with_capacity(cells.len());
                        let mut has_remaining = false;
                        for (cell_index, cell) in cells.iter().enumerate() {
                            let cell_width = if row.span_all {
                                width
                            } else {
                                col_weights.get(cell_index).copied().unwrap_or(1.0) * width
                            };
                            let lines = wrap_table_text(cell, cell_width, TABLE_BODY_SIZE);
                            let split = lines.len().min(lines_per_page);
                            has_remaining |= split < lines.len();
                            first_cells.push(lines[..split].join("\n"));
                            remaining_cells.push(lines[split..].join("\n"));
                        }
                        let mut first = row.clone();
                        first.cells = first_cells;
                        if let LayoutBlock::Table {
                            rows: fragment_rows,
                            ..
                        } = &mut fragment
                        {
                            fragment_rows.push(first);
                        }
                        if has_remaining {
                            let mut rest = row.clone();
                            rest.cells = remaining_cells;
                            remainder = Some(rest);
                        } else {
                            count = 1;
                        }
                    }
                    height += block_height(&fragment, width);
                    page_blocks.push(fragment);
                    progressed = true;
                    if let LayoutBlock::Table { rows, .. } = &mut blocks[index] {
                        rows.drain(..count);
                        if let Some(rest) = remainder {
                            rows[0] = rest;
                        }
                        if rows.is_empty() {
                            index += 1;
                        } else {
                            break;
                        }
                    }
                } else {
                    let block_h = block_height(&blocks[index], width);
                    if height + block_h > limit {
                        if let LayoutBlock::Text { lines, size_pt, .. } = &mut blocks[index] {
                            let count = (((limit - height) / (*size_pt * TEXT_LINE_MM_PER_PT))
                                .floor()
                                .max(0.0) as usize)
                                .min(lines.len().saturating_sub(1));
                            if count > 0 {
                                let remaining = lines.split_off(count);
                                let mut continuation = blocks[index].clone();
                                if let LayoutBlock::Text { lines, .. } = &mut continuation {
                                    *lines = remaining;
                                }
                                page_blocks.push(blocks[index].clone());
                                blocks[index] = continuation;
                                break;
                            }
                        }
                        if progressed {
                            break;
                        }
                        return Err("Un elemento no cabe en el área imprimible.".to_owned());
                    }
                    height += block_h;
                    page_blocks.push(blocks[index].clone());
                    index += 1;
                    progressed = true;
                }
            }
            panel_positions[panel_index] = index;
            any_remaining |= index < blocks.len();
            panels.push(LayoutPanel {
                x_mm: panels_geometry[panel_index].0,
                width_mm: width,
                has_letterhead: document.panels[panel_index]
                    .sections
                    .first()
                    .is_some_and(|section| matches!(section, Section::Letterhead)),
                blocks: page_blocks,
            });
        }
        pages.push(LayoutPage { panels });
        if !any_remaining {
            break;
        }
    }

    if pages.is_empty() {
        pages.push(LayoutPage {
            panels: panels_geometry
                .iter()
                .map(|(x, width)| LayoutPanel {
                    x_mm: *x,
                    width_mm: *width,
                    has_letterhead: false,
                    blocks: Vec::new(),
                })
                .collect(),
        });
    }

    let page_total = pages.len();
    for (page_index, page) in pages.iter_mut().enumerate() {
        let is_last = page_index + 1 == page_total;
        for (panel_index, panel) in page.panels.iter_mut().enumerate() {
            let has_signature_qr = (force_signature_qr && panel_index == 0)
                || document.panels[panel_index]
                    .sections
                    .iter()
                    .any(|section| matches!(section, Section::SignatureQr));
            if is_last && has_signature_qr {
                panel
                    .blocks
                    .extend(make_signature_qr_blocks(meta, panel.width_mm));
            }
        }
    }

    Ok(DocumentLayout {
        primary: document.letterhead.colors.primary.clone(),
        accent: document.letterhead.colors.accent.clone(),
        page_width_mm: page_width,
        page_height_mm: page_height,
        margin_mm: margin,
        pages,
        images: if meta.draft_copy {
            Vec::new()
        } else {
            document.images.clone()
        },
        logo: document.letterhead.logo_asset_id.as_ref().map(|id| {
            if meta.draft_copy {
                LayoutLogo::Placeholder("Logo")
            } else {
                LayoutLogo::Asset(id.clone())
            }
        }),
        draft_notice: meta.draft_copy.then_some("BORRADOR — NO EMITIDO"),
    })
}

#[component]
fn A4PreviewFonts() -> Element {
    static CSS: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        #[cfg(not(feature = "desktop"))]
        let (regular, bold) = (
            asset!("/assets/fonts/NotoSans-Regular.ttf"),
            asset!("/assets/fonts/NotoSans-Bold.ttf"),
        );
        #[cfg(feature = "desktop")]
        let (regular, bold) = {
            use base64::{display::Base64Display, engine::general_purpose::STANDARD};
            (
                Base64Display::new(
                    include_bytes!("../assets/fonts/NotoSans-Regular.ttf"),
                    &STANDARD,
                ),
                Base64Display::new(
                    include_bytes!("../assets/fonts/NotoSans-Bold.ttf"),
                    &STANDARD,
                ),
            )
        };
        let prefix = if cfg!(feature = "desktop") {
            "data:font/ttf;base64,"
        } else {
            ""
        };
        format!(
            "@font-face{{font-family:'Prescription Noto Sans';src:url('{prefix}{regular}') format('truetype');font-weight:400}}\
             @font-face{{font-family:'Prescription Noto Sans';src:url('{prefix}{bold}') format('truetype');font-weight:700}}"
        )
    });
    rsx! { document::Style { "{CSS.as_str()}" } }
}

#[component]
pub fn A4Preview(
    doc_json: String,
    values: Vec<(String, String)>,
    margin_mm: u32,
    #[props(default)] medications: Option<Vec<MedicationBlock>>,
    #[props(default)] meta: Option<DocumentMeta>,
    #[props(default)] image_sources: Vec<(String, String)>,
    #[props(default)] sample: bool,
) -> Element {
    let document = match parse_document(&doc_json) {
        Ok(document) => document,
        Err(error) => {
            return rsx! { ErrorText { text: error } };
        }
    };
    let meta = meta.unwrap_or_default();
    let sample = sample && !meta.draft_copy;
    let values = if sample && values.is_empty() {
        sample_values()
    } else {
        values
    };
    let effective_medications = medications.unwrap_or_else(|| {
        if sample {
            document.medications.clone()
        } else {
            Vec::new()
        }
    });
    let has_tables = document.panels.iter().any(|panel| {
        panel.sections.iter().any(|section| {
            matches!(
                section,
                Section::MedicationTable { .. } | Section::IndicationList { .. }
            )
        })
    });
    let preview_medications = if sample && effective_medications.is_empty() && has_tables {
        sample_medications()
    } else {
        effective_medications
    };
    let mut header_warnings = Vec::new();
    header_warnings.extend(resolve_text(&document.letterhead.doctor_details, &values).1);
    header_warnings.extend(resolve_text(&document.letterhead.clinic_details, &values).1);
    for panel in &document.panels {
        if !panel.title.trim().is_empty() {
            header_warnings.extend(resolve_text(&panel.title, &values).1);
        }
        for section in &panel.sections {
            match section {
                Section::FreeText { title, text } => {
                    header_warnings.extend(resolve_text(title, &values).1);
                    header_warnings.extend(resolve_text(text, &values).1);
                }
                Section::Validity {
                    label_1_day,
                    label_3_days,
                } => {
                    header_warnings.extend(resolve_text(label_1_day, &values).1);
                    header_warnings.extend(resolve_text(label_3_days, &values).1);
                }
                _ => {}
            }
        }
    }
    let layout = match paginate_document(&document, &values, margin_mm, &preview_medications, &meta)
    {
        Ok(layout) => layout,
        Err(error) => return rsx! { ErrorText { text: error } },
    };
    let total = layout.pages.len();
    let (sources, qr) = if layout.draft_notice.is_some() {
        (BTreeMap::new(), None)
    } else {
        (
            image_sources.into_iter().collect(),
            meta.qr_data_url.as_deref(),
        )
    };
    let landscape_class = if layout.page_width_mm > layout.page_height_mm {
        "a4-page--landscape"
    } else {
        ""
    };
    let warning_text = header_warnings.join(", ");

    rsx! {
        A4PreviewFonts {}
        div {
            class: "a4-pages",
            for (index, page) in layout.pages.iter().enumerate() {
                div {
                    key: "{index}",
                    class: "a4-page {landscape_class}",
                    style: "padding: {layout.margin_mm}mm;",
                    div {
                        class: "a4-panels",
                        for panel in page.panels.iter() {
                            div {
                                class: "a4-panel",
                                style: "width: {panel.width_mm}mm;",
                                if panel.has_letterhead {
                                    match layout.logo.as_ref() {
                                        Some(LayoutLogo::Placeholder(label)) => rsx! {
                                            span { style: "position: absolute; right: 0; top: 0; width: 18mm; height: 18mm; display: grid; place-items: center; font-size: 8pt;", "{label}" }
                                        },
                                        Some(LayoutLogo::Asset(id)) => rsx! {
                                            if let Some(source) = sources.get(id) {
                                                img { src: "{source}", alt: "Logotipo", style: "position: absolute; right: 0; top: 0; width: 18mm; height: 18mm; object-fit: contain;" }
                                            }
                                        },
                                        None => rsx! {},
                                    }
                                }
                                for block in panel.blocks.iter() {
                                    { render_layout_block(block, &layout, panel, &sources, qr) }
                                }
                            }
                        }
                    }
                    if let Some(notice) = layout.draft_notice {
                        strong { style: "position: absolute; left: 5mm; bottom: 1mm; color: var(--color-plum); font-size: 10pt;", "{notice}" }
                    }
                    p { class: "a4-page-no", "Página {index + 1} de {total}" }
                }
            }
            if !header_warnings.is_empty() {
                div {
                    class: "a4-warnings",
                    p { "Variables no válidas en la cabecera o el pie: {warning_text}" }
                }
            }
        }
    }
}

fn render_layout_block(
    block: &LayoutBlock,
    layout: &DocumentLayout,
    panel: &LayoutPanel,
    sources: &BTreeMap<String, String>,
    qr: Option<&str>,
) -> Element {
    match block {
        LayoutBlock::Text {
            lines,
            size_pt,
            bold,
            color,
            bold_prefix,
        } => {
            let color_hex = match color {
                TextColor::Primary => layout.primary.clone(),
                TextColor::Accent => layout.accent.clone(),
                TextColor::Ink => "#111111".to_owned(),
                TextColor::Muted => "#555555".to_owned(),
            };
            let bold_class = if *bold { "a4-text--bold" } else { "" };
            let line_height = size_pt * TEXT_LINE_MM_PER_PT;
            rsx! {
                div {
                    class: "a4-text",
                    for line in lines.iter() {
                        p {
                            class: "{bold_class}",
                            style: "font-size: {size_pt}pt; line-height: {line_height}mm; color: {color_hex};",
                            if let Some(prefix) = bold_prefix.as_ref().filter(|prefix| line.starts_with(prefix.as_str())) {
                                span { class: "a4-text--bold", "{prefix}" }
                                "{line.strip_prefix(prefix).unwrap_or(line)}"
                            } else {
                                "{line}"
                            }
                        }
                    }
                }
            }
        }
        LayoutBlock::Rule => {
            let color = layout.primary.clone();
            rsx! {
                div { class: "a4-rule", style: "border-color: {color};" }
            }
        }
        LayoutBlock::Table {
            header,
            rows,
            col_weights,
        } => {
            let count = header.len();
            rsx! {
                table { class: "a4-table",
                    colgroup {
                        for weight in col_weights.iter() {
                            col { style: "width: {weight * 100.0}%;" }
                        }
                    }
                    thead {
                        tr {
                            for (index, caption) in header.iter().enumerate() {
                                th { "{wrap_table_text(caption, panel.width_mm * col_weights.get(index).copied().unwrap_or(1.0), TABLE_HEADER_SIZE).join(\"\\n\")}" }
                            }
                        }
                    }
                    tbody {
                        for row in rows.iter() {
                            if row.span_all {
                                tr {
                                    td { colspan: "{count}",
                                        if row.bold {
                                            strong { "{wrap_table_text(&row.cells.join(\" \"), panel.width_mm, TABLE_BODY_SIZE).join(\"\\n\")}" }
                                        } else {
                                            "{wrap_table_text(&row.cells.join(\" \"), panel.width_mm, TABLE_BODY_SIZE).join(\"\\n\")}"
                                        }
                                    }
                                }
                            } else {
                                tr {
                                    for (index, cell) in row.cells.iter().enumerate() {
                                        td {
                                            if row.bold {
                                                strong { "{wrap_table_text(cell, panel.width_mm * col_weights.get(index).copied().unwrap_or(1.0), TABLE_BODY_SIZE).join(\"\\n\")}" }
                                            } else {
                                                "{wrap_table_text(cell, panel.width_mm * col_weights.get(index).copied().unwrap_or(1.0), TABLE_BODY_SIZE).join(\"\\n\")}"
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
        LayoutBlock::Image { slot_index } => {
            if let Some(image) = layout.images.get(*slot_index) {
                if let Some(source) = image.asset_id.as_ref().and_then(|id| sources.get(id)) {
                    rsx! {
                        div { class: "a4-image-wrap", style: "height: 29mm; margin: 0; flex-shrink: 0;",
                            img { class: "a4-image", style: "max-height: 27mm;", src: "{source}", alt: "{image.caption}" }
                        }
                    }
                } else {
                    rsx! {
                        div { class: "a4-image-wrap", style: "height: 29mm; margin: 0; flex-shrink: 0;",
                            p { "Imagen" }
                        }
                    }
                }
            } else {
                rsx! {}
            }
        }
        LayoutBlock::ImagePlaceholder(label) => rsx! {
            div { style: "height: 29mm; flex-shrink: 0; display: grid; place-items: center; font-size: 8pt;", "{label}" }
        },
        LayoutBlock::Spacer { height_mm } => {
            rsx! {
                div { style: "height: {height_mm}mm;" }
            }
        }
        LayoutBlock::Qr { label } => {
            let qr_size = if layout
                .pages
                .first()
                .is_some_and(|page| page.panels.len() > 1)
            {
                18.0
            } else {
                25.0
            };
            rsx! {
                div {
                    class: "a4-qr",
                    style: "width: {qr_size}mm; height: {qr_size}mm;",
                    if let Some(label) = label {
                        span { style: "display: grid; height: 100%; place-items: center; font-size: 7pt;", "{label}" }
                    } else if let Some(source) = qr {
                        img { src: "{source}", alt: "Código QR de verificación" }
                    } else {
                        div { class: "a4-qr-placeholder", "QR de verificación" }
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn save_document(
    mut saving: Signal<bool>,
    mut message: Signal<String>,
    saved_version: Signal<Option<String>>,
    template_id: String,
    owner_type: String,
    owner_id: String,
    actor_id: String,
    base_updated_at: Option<String>,
    base_status: Option<String>,
    margin: u32,
    document: TemplateDocument,
    on_saved: EventHandler<(String, String, u32)>,
    on_local_saved: EventHandler<()>,
) {
    if saving() {
        return;
    }
    if let Err(error) = validate_document(&document) {
        message.set(error);
        return;
    }
    let doc_json = match serde_json::to_string(&document) {
        Ok(json) => json,
        Err(_) => {
            message.set("No se pudo preparar el documento.".to_owned());
            return;
        }
    };
    let theme = json!({ "margin_mm": margin }).to_string();
    let existing = saved_version();
    saving.set(true);
    message.set(String::new());
    #[cfg(feature = "desktop")]
    {
        let _ = &on_saved;
        let base_version_id = existing.clone();
        spawn(async move {
            let result = desktop_local::open_local_db().and_then(|mut conn| {
                desktop_local::save_template_draft(
                    &mut conn,
                    &template_id,
                    &owner_type,
                    &owner_id,
                    &doc_json,
                    &theme,
                    base_version_id.as_deref(),
                    base_updated_at.as_deref(),
                    base_status.as_deref(),
                    &actor_id,
                )
            });
            saving.set(false);
            match result {
                Ok(_) => {
                    message.set("Borrador guardado localmente.".to_owned());
                    on_local_saved.call(());
                }
                Err(error) => message.set(error),
            }
        });
        return;
    }
    #[cfg(not(feature = "desktop"))]
    {
        let _ = (
            &owner_type,
            &owner_id,
            &actor_id,
            &base_updated_at,
            &base_status,
        );
        let _ = &on_local_saved;
        let mut saved_version = saved_version;
        spawn(async move {
            let result = match existing {
                Some(version_id) => {
                    api::update_template_version(&template_id, &version_id, &doc_json, &theme).await
                }
                None => api::create_template_version(&template_id, &doc_json, &theme).await,
            };
            saving.set(false);
            match result {
                Ok(version) => {
                    saved_version.set(Some(version.id.clone()));
                    message.set("Borrador guardado.".to_owned());
                    on_saved.call((version.id, doc_json, margin));
                }
                Err(error) => message.set(
                    if error.starts_with("No se pudo contactar")
                        || error.starts_with("No se pudo leer la respuesta")
                        || error.starts_with("La solicitud falló")
                    {
                        "No se pudo guardar el borrador.".to_owned()
                    } else {
                        error
                    },
                ),
            }
        });
    }
}

fn section_label(section: &Section) -> &'static str {
    match section {
        Section::Letterhead => "Membrete",
        Section::PatientFields { .. } => "Datos del paciente",
        Section::Validity { .. } => "Vigencia",
        Section::Diagnosis { .. } => "Diagnóstico",
        Section::FreeText { .. } => "Texto libre",
        Section::MedicationTable { .. } => "Tabla de medicamentos",
        Section::IndicationList { .. } => "Lista de indicaciones",
        Section::WarningSigns => "Signos de alarma",
        Section::Recommendations => "Recomendaciones",
        Section::PrescriberBlock => "Datos del prescriptor",
        Section::ReceptionBlock => "Recepción",
        Section::SignatureQr => "Firma y QR",
    }
}

const ALL_FIELD_KINDS: [FieldKind; 8] = [
    FieldKind::RecetarioType,
    FieldKind::IssueDate,
    FieldKind::IssueTime,
    FieldKind::PatientNationalId,
    FieldKind::PatientHcl,
    FieldKind::PatientName,
    FieldKind::PatientAge,
    FieldKind::PatientSex,
];

fn default_section(type_value: &str) -> Section {
    match type_value {
        "letterhead" => Section::Letterhead,
        "patient_fields" => Section::PatientFields {
            fields: ALL_FIELD_KINDS.to_vec(),
        },
        "validity" => Section::Validity {
            label_1_day: "1 DIA".to_owned(),
            label_3_days: "3 DIAS".to_owned(),
        },
        "diagnosis" => Section::Diagnosis {
            show_allergies: false,
        },
        "medication_table" => Section::MedicationTable {
            style: MedicationTableStyle::Compact,
            header_captions: medication_table_compact_headers(),
            show_observations: true,
        },
        "indication_list" => Section::IndicationList {
            show_observations: true,
        },
        "warning_signs" => Section::WarningSigns,
        "recommendations" => Section::Recommendations,
        "prescriber_block" => Section::PrescriberBlock,
        "reception_block" => Section::ReceptionBlock,
        "signature_qr" => Section::SignatureQr,
        _ => Section::FreeText {
            title: String::new(),
            text: String::new(),
        },
    }
}

fn panel_is_non_empty(panel: &Panel) -> bool {
    !panel.title.trim().is_empty()
        || panel
            .sections
            .iter()
            .any(|section| !matches!(section, Section::Letterhead))
}

#[component]
pub fn TemplateDocumentForm(
    template_id: String,
    version_id: Option<String>,
    initial_doc: String,
    initial_margin_mm: u32,
    owner_type: String,
    owner_id: String,
    actor_id: String,
    base_updated_at: Option<String>,
    base_status: Option<String>,
    can_upload_image: bool,
    on_saved: EventHandler<(String, String, u32)>,
    on_local_saved: EventHandler<()>,
) -> Element {
    let mut document =
        use_signal(|| parse_document(&initial_doc).unwrap_or_else(|_| TemplateDocument::default()));
    let saved_version = use_signal(|| version_id.clone());
    let mut margin = use_signal(|| initial_margin_mm.clamp(5, 40));
    let mut picker = use_signal(String::new);
    let mut new_section_type = use_signal(|| "free_text".to_owned());
    let panel_two_non_empty = document()
        .panels
        .get(1)
        .map(panel_is_non_empty)
        .unwrap_or(false);
    let message = use_signal(String::new);
    let saving = use_signal(|| false);
    let mut sync = use_context::<Signal<SyncStatus>>();
    let mut checking_connection = use_signal(|| false);
    let mut uploading = use_signal(|| false);
    let mut upload_message = use_signal(String::new);
    let mut upload_error = use_signal(String::new);
    let mut library = use_resource(|| async move { api::fetch_assets().await });
    let library_state = library();
    let library_rows = library_state
        .as_ref()
        .and_then(|result| result.as_ref().ok())
        .map(|library| library.assets.as_slice())
        .unwrap_or_default();
    let upload_template_id = template_id.clone();
    let on_upload = move |event: FormEvent| {
        let Some(file) = event.files().first().cloned() else {
            return;
        };
        if !can_upload_image || uploading() {
            return;
        }
        uploading.set(true);
        upload_message.set(String::new());
        upload_error.set(String::new());
        let template_id = upload_template_id.clone();
        spawn(async move {
            if !crate::http::is_server_reachable().await {
                sync.write().online = false;
                upload_error.set(
                    "Subir imágenes requiere conexión. No se ha encolado ninguna imagen."
                        .to_owned(),
                );
                uploading.set(false);
                return;
            }
            match file.read_bytes().await {
                Ok(bytes) => {
                    match api::upload_template_image(&template_id, file.name(), bytes.to_vec())
                        .await
                    {
                        Ok(_) => {
                            upload_message.set("Imagen agregada a la biblioteca. Selecciónala en un espacio de imagen; el borrador no se ha guardado ni publicado.".to_owned());
                            library.restart();
                        }
                        Err(error) => upload_error.set(error),
                    }
                }
                Err(_) => upload_error.set("No se pudo leer el archivo.".to_owned()),
            }
            uploading.set(false);
        });
    };

    rsx! {
        SectionCard { title: "Membrete".to_owned(), description: None,
            FormGrid { columns: FormColumns::Two,
                SelectField {
                    label: "Logo de la clínica".to_owned(),
                    value: document().letterhead.logo_asset_id.clone().unwrap_or_default(),
                    onchange: move |value: String| {
                        document.write().letterhead.logo_asset_id =
                            if value.is_empty() { None } else { Some(value) };
                    },
                    wide: false,
                    hint: None,
                    error: None,
                    disabled: false,
                    hide_label: false,
                    option { value: "", selected: document().letterhead.logo_asset_id.is_none(), "Sin logo" }
                    for asset in library_rows.iter() {
                        option { value: "{asset.id}", selected: document().letterhead.logo_asset_id.as_deref() == Some(asset.id.as_str()), "{asset_label(asset)}" }
                    }
                }
                TextField {
                    label: "Color principal".to_owned(),
                    value: document().letterhead.colors.primary.clone(),
                    oninput: move |value| {
                        document.write().letterhead.colors.primary = value;
                    },
                    input_type: "color".to_owned(),
                    placeholder: String::new(),
                    hint: None,
                    error: None,
                    autocomplete: "off".to_owned(),
                    spellcheck: false,
                    required: false,
                    disabled: false,
                    readonly: false,
                    min: None,
                    max: None,
                    step: None,
                    wide: false,
                    hide_label: false,
                }
                TextField {
                    label: "Color de acento".to_owned(),
                    value: document().letterhead.colors.accent.clone(),
                    oninput: move |value| {
                        document.write().letterhead.colors.accent = value;
                    },
                    input_type: "color".to_owned(),
                    placeholder: String::new(),
                    hint: None,
                    error: None,
                    autocomplete: "off".to_owned(),
                    spellcheck: false,
                    required: false,
                    disabled: false,
                    readonly: false,
                    min: None,
                    max: None,
                    step: None,
                    wide: false,
                    hide_label: false,
                }
                TextField {
                    label: "Márgenes (mm)".to_owned(),
                    value: margin().to_string(),
                    oninput: move |value: String| {
                        if let Ok(parsed) = value.parse::<u32>() {
                            margin.set(parsed.clamp(5, 40));
                        }
                    },
                    input_type: "number".to_owned(),
                    placeholder: String::new(),
                    hint: None,
                    error: None,
                    autocomplete: "off".to_owned(),
                    spellcheck: false,
                    required: false,
                    disabled: false,
                    readonly: false,
                    min: Some("5".to_owned()),
                    max: Some("40".to_owned()),
                    step: None,
                    wide: false,
                    hide_label: false,
                }
                TextField {
                    label: "Código de formulario".to_owned(),
                    value: document().letterhead.form_code.clone().unwrap_or_default(),
                    oninput: move |value: String| {
                        document.write().letterhead.form_code =
                            if value.is_empty() { None } else { Some(value) };
                    },
                    input_type: "text".to_owned(),
                    placeholder: String::new(),
                    hint: None,
                    error: None,
                    autocomplete: "off".to_owned(),
                    spellcheck: false,
                    required: false,
                    disabled: false,
                    readonly: false,
                    min: None,
                    max: None,
                    step: None,
                    wide: false,
                    hide_label: false,
                }
                TextAreaField {
                    label: "Datos del médico".to_owned(),
                    value: document().letterhead.doctor_details.clone(),
                    oninput: move |value| {
                        document.write().letterhead.doctor_details = value;
                    },
                    placeholder: String::new(),
                    wide: true,
                    hint: None,
                    error: None,
                    required: false,
                    disabled: false,
                    readonly: false,
                    hide_label: false,
                    rows: None,
                }
                TextAreaField {
                    label: "Datos de la clínica".to_owned(),
                    value: document().letterhead.clinic_details.clone(),
                    oninput: move |value| {
                        document.write().letterhead.clinic_details = value;
                    },
                    placeholder: String::new(),
                    wide: true,
                    hint: None,
                    error: None,
                    required: false,
                    disabled: false,
                    readonly: false,
                    hide_label: false,
                    rows: None,
                }
            }
        }
        SectionCard { title: "Página".to_owned(), description: None,
            FormGrid { columns: FormColumns::Two,
                SelectField {
                    label: "Orientación".to_owned(),
                    value: match document().page.orientation {
                        Orientation::Portrait => "portrait".to_owned(),
                        Orientation::Landscape => "landscape".to_owned(),
                    },
                    onchange: move |value: String| {
                        let mut draft = document.write();
                        match value.as_str() {
                            "landscape" => {
                                draft.page.orientation = Orientation::Landscape;
                                draft.page.panel_count = 2;
                                if draft.panels.len() < 2 {
                                    draft.panels.push(Panel {
                                        title: String::new(),
                                        sections: vec![Section::Letterhead],
                                    });
                                }
                            }
                            _ => {
                                if draft.panels.get(1).map(panel_is_non_empty).unwrap_or(false) {
                                    return;
                                }
                                draft.page.orientation = Orientation::Portrait;
                                draft.page.panel_count = 1;
                                draft.panels.truncate(1);
                            }
                        }
                    },
                    wide: false,
                    hint: None,
                    error: None,
                    disabled: false,
                    hide_label: false,
                    option { value: "portrait", "Retrato" }
                    option { value: "landscape", "Paisaje" }
                }
                SelectField {
                    label: "Paneles".to_owned(),
                    value: document().page.panel_count.to_string(),
                    onchange: move |value: String| {
                        if let Ok(count) = value.parse::<u32>() {
                            let count = count.clamp(1, 2);
                            let mut draft = document.write();
                            if count == 1
                                && draft.panels.get(1).map(panel_is_non_empty).unwrap_or(false)
                            {
                                return;
                            }
                            draft.page.panel_count = count;
                            while draft.panels.len() < count as usize {
                                draft.panels.push(Panel {
                                    title: String::new(),
                                    sections: vec![Section::Letterhead],
                                });
                            }
                            if draft.panels.len() > count as usize {
                                draft.panels.truncate(count as usize);
                            }
                        }
                    },
                    wide: false,
                    hint: if panel_two_non_empty {
                        Some("Vacía el panel 2 antes de reducir.".to_owned())
                    } else {
                        None
                    },
                    error: None,
                    disabled: false,
                    hide_label: false,
                    option { value: "1", disabled: panel_two_non_empty, "1" }
                    option { value: "2", "2" }
                }
            }
        }
        for panel_index in 0..document().panels.len() {
            SectionCard {
                title: format!(
                    "Panel {} — {}",
                    panel_index + 1,
                    document().panels[panel_index].title
                ),
                description: None,
                FormGrid { columns: FormColumns::Two,
                    TextField {
                        label: "Título del panel".to_owned(),
                        value: document().panels[panel_index].title.clone(),
                        oninput: move |value| {
                            document.write().panels[panel_index].title = value;
                        },
                        input_type: "text".to_owned(),
                        placeholder: String::new(),
                        hint: None,
                        error: None,
                        autocomplete: "off".to_owned(),
                        spellcheck: true,
                        required: false,
                        disabled: false,
                        readonly: false,
                        min: None,
                        max: None,
                        step: None,
                        wide: true,
                        hide_label: false,
                    }
                }
                for section_index in 0..document().panels[panel_index].sections.len() {
                    Card {
                        key: "section-{panel_index}-{section_index}",
                        p { class: "ui-text-subheading", "{section_label(&document().panels[panel_index].sections[section_index])}" }
                        match document().panels[panel_index].sections[section_index].clone() {
                            Section::FreeText { title, text } => rsx! {
                                TextField {
                                    label: "Título".to_owned(),
                                    value: title,
                                    oninput: move |value| {
                                        if let Section::FreeText { title, .. } =
                                            &mut document.write().panels[panel_index].sections[section_index]
                                        {
                                            *title = value;
                                        }
                                    },
                                    input_type: "text".to_owned(),
                                    placeholder: String::new(),
                                    hint: None,
                                    error: None,
                                    autocomplete: "off".to_owned(),
                                    spellcheck: true,
                                    required: false,
                                    disabled: false,
                                    readonly: false,
                                    min: None,
                                    max: None,
                                    step: None,
                                    wide: false,
                                    hide_label: false,
                                }
                                TextAreaField {
                                    label: "Texto".to_owned(),
                                    value: text,
                                    oninput: move |value| {
                                        if let Section::FreeText { text, .. } =
                                            &mut document.write().panels[panel_index].sections[section_index]
                                        {
                                            *text = value;
                                        }
                                    },
                                    placeholder: String::new(),
                                    wide: true,
                                    hint: None,
                                    error: None,
                                    required: false,
                                    disabled: false,
                                    readonly: false,
                                    hide_label: false,
                                    rows: None,
                                }
                                SelectField {
                                    label: "Variable".to_owned(),
                                    value: picker(),
                                    onchange: move |value: String| picker.set(value),
                                    wide: false,
                                    hint: None,
                                    error: None,
                                    disabled: false,
                                    hide_label: false,
                                    option { value: "", "Elige una variable" }
                                    for variable in TEMPLATE_VARIABLES {
                                        option { value: "{variable}", "{variable_label(variable)} — {variable}" }
                                    }
                                }
                                Button {
                                    variant: ButtonVariant::Secondary,
                                    onclick: move |_| {
                                        if !picker().is_empty() {
                                            if let Section::FreeText { text, .. } =
                                                &mut document.write().panels[panel_index].sections[section_index]
                                            {
                                                text.push_str(&format!("{{{{{}}}}}", picker()));
                                            }
                                        }
                                    },
                                    "Insertar variable"
                                }
                            },
                            Section::PatientFields { fields } => rsx! {
                                for kind in ALL_FIELD_KINDS {
                                    CheckboxField {
                                        label: variable_label(field_variable(&kind)).to_owned(),
                                        description: None,
                                        checked: fields.contains(&kind),
                                        onchange: move |checked: bool| {
                                            let mut draft = document.write();
                                            if let Section::PatientFields { fields } =
                                                &mut draft.panels[panel_index].sections[section_index]
                                            {
                                                if checked {
                                                    if !fields.contains(&kind) {
                                                        fields.push(kind);
                                                    }
                                                } else {
                                                    fields.retain(|field| *field != kind);
                                                }
                                            }
                                        },
                                        disabled: false,
                                        wide: false,
                                    }
                                }
                            },
                            Section::Validity { label_1_day, label_3_days } => rsx! {
                                TextField {
                                    label: "Etiqueta 1 día".to_owned(),
                                    value: label_1_day,
                                    oninput: move |value| {
                                        if let Section::Validity { label_1_day, .. } =
                                            &mut document.write().panels[panel_index].sections[section_index]
                                        {
                                            *label_1_day = value;
                                        }
                                    },
                                    input_type: "text".to_owned(),
                                    placeholder: String::new(),
                                    hint: None,
                                    error: None,
                                    autocomplete: "off".to_owned(),
                                    spellcheck: true,
                                    required: false,
                                    disabled: false,
                                    readonly: false,
                                    min: None,
                                    max: None,
                                    step: None,
                                    wide: false,
                                    hide_label: false,
                                }
                                TextField {
                                    label: "Etiqueta 3 días".to_owned(),
                                    value: label_3_days,
                                    oninput: move |value| {
                                        if let Section::Validity { label_3_days, .. } =
                                            &mut document.write().panels[panel_index].sections[section_index]
                                        {
                                            *label_3_days = value;
                                        }
                                    },
                                    input_type: "text".to_owned(),
                                    placeholder: String::new(),
                                    hint: None,
                                    error: None,
                                    autocomplete: "off".to_owned(),
                                    spellcheck: true,
                                    required: false,
                                    disabled: false,
                                    readonly: false,
                                    min: None,
                                    max: None,
                                    step: None,
                                    wide: false,
                                    hide_label: false,
                                }
                            },
                            Section::Diagnosis { show_allergies } => rsx! {
                                CheckboxField {
                                    label: "Mostrar alergias".to_owned(),
                                    description: None,
                                    checked: show_allergies,
                                    onchange: move |checked: bool| {
                                        if let Section::Diagnosis { show_allergies } =
                                            &mut document.write().panels[panel_index].sections[section_index]
                                        {
                                            *show_allergies = checked;
                                        }
                                    },
                                    disabled: false,
                                    wide: false,
                                }
                            },
                            Section::MedicationTable { style, header_captions, show_observations } => rsx! {
                                SelectField {
                                    label: "Estilo".to_owned(),
                                    value: match style {
                                        MedicationTableStyle::Full => "full".to_owned(),
                                        MedicationTableStyle::FullWithObservations => "full_with_observations".to_owned(),
                                        MedicationTableStyle::Compact => "compact".to_owned(),
                                    },
                                    onchange: move |value: String| {
                                        let mut draft = document.write();
                                        if let Section::MedicationTable { style, header_captions, .. } =
                                            &mut draft.panels[panel_index].sections[section_index]
                                        {
                                            match value.as_str() {
                                                "full" => {
                                                    *style = MedicationTableStyle::Full;
                                                    *header_captions = medication_table_full_headers();
                                                }
                                                "full_with_observations" => {
                                                    *style = MedicationTableStyle::FullWithObservations;
                                                    *header_captions = medication_table_full_headers();
                                                }
                                                _ => {
                                                    *style = MedicationTableStyle::Compact;
                                                    *header_captions = medication_table_compact_headers();
                                                }
                                            }
                                        }
                                    },
                                    wide: false,
                                    hint: None,
                                    error: None,
                                    disabled: false,
                                    hide_label: false,
                                    option { value: "full", "Completa (6 columnas)" }
                                    option { value: "full_with_observations", "Completa con observaciones" }
                                    option { value: "compact", "Compacta (4 columnas)" }
                                }
                                for caption_index in 0..header_captions.len() {
                                    TextField {
                                        label: format!("Columna {}", caption_index + 1),
                                        value: header_captions[caption_index].clone(),
                                        oninput: move |value| {
                                            if let Section::MedicationTable { header_captions, .. } =
                                                &mut document.write().panels[panel_index].sections[section_index]
                                            {
                                                if caption_index < header_captions.len() {
                                                    header_captions[caption_index] = value;
                                                }
                                            }
                                        },
                                        input_type: "text".to_owned(),
                                        placeholder: String::new(),
                                        hint: None,
                                        error: None,
                                        autocomplete: "off".to_owned(),
                                        spellcheck: true,
                                        required: false,
                                        disabled: false,
                                        readonly: false,
                                        min: None,
                                        max: None,
                                        step: None,
                                        wide: false,
                                        hide_label: false,
                                    }
                                }
                                CheckboxField {
                                    label: "Mostrar observaciones".to_owned(),
                                    description: None,
                                    checked: show_observations,
                                    onchange: move |checked: bool| {
                                        if let Section::MedicationTable { show_observations, .. } =
                                            &mut document.write().panels[panel_index].sections[section_index]
                                        {
                                            *show_observations = checked;
                                        }
                                    },
                                    disabled: false,
                                    wide: false,
                                }
                            },
                            Section::IndicationList { show_observations } => rsx! {
                                CheckboxField {
                                    label: "Mostrar observaciones".to_owned(),
                                    description: None,
                                    checked: show_observations,
                                    onchange: move |checked: bool| {
                                        if let Section::IndicationList { show_observations } =
                                            &mut document.write().panels[panel_index].sections[section_index]
                                        {
                                            *show_observations = checked;
                                        }
                                    },
                                    disabled: false,
                                    wide: false,
                                }
                            },
                            Section::Letterhead
                            | Section::WarningSigns
                            | Section::Recommendations
                            | Section::PrescriberBlock
                            | Section::ReceptionBlock
                            | Section::SignatureQr => rsx! {
                                p { class: "ui-text-body-sm", "Sin campos editables." }
                            },
                        }
                        ActionRow {
                            Button {
                                variant: ButtonVariant::Secondary,
                                disabled: section_index == 0,
                                onclick: move |_| {
                                    if section_index > 0 {
                                        document.write().panels[panel_index].sections.swap(section_index - 1, section_index);
                                    }
                                },
                                "Subir"
                            }
                            Button {
                                variant: ButtonVariant::Secondary,
                                disabled: section_index + 1
                                    >= document().panels[panel_index].sections.len(),
                                onclick: move |_| {
                                    let len = document.write().panels[panel_index].sections.len();
                                    if section_index + 1 < len {
                                        document.write().panels[panel_index].sections.swap(section_index, section_index + 1);
                                    }
                                },
                                "Bajar"
                            }
                            Button {
                                variant: ButtonVariant::Danger,
                                onclick: move |_| {
                                    document.write().panels[panel_index].sections.remove(section_index);
                                },
                                "Quitar"
                            }
                        }
                    }
                }
                FormGrid { columns: FormColumns::Two,
                    SelectField {
                        label: "Tipo de sección".to_owned(),
                        value: new_section_type(),
                        onchange: move |value: String| new_section_type.set(value),
                        wide: false,
                        hint: None,
                        error: None,
                        disabled: false,
                        hide_label: false,
                        option { value: "letterhead", "Membrete" }
                        option { value: "patient_fields", "Datos del paciente" }
                        option { value: "validity", "Vigencia" }
                        option { value: "diagnosis", "Diagnóstico" }
                        option { value: "free_text", "Texto libre" }
                        option { value: "medication_table", "Tabla de medicamentos" }
                        option { value: "indication_list", "Lista de indicaciones" }
                        option { value: "warning_signs", "Signos de alarma" }
                        option { value: "recommendations", "Recomendaciones" }
                        option { value: "prescriber_block", "Datos del prescriptor" }
                        option { value: "reception_block", "Recepción" }
                        option { value: "signature_qr", "Firma y QR" }
                    }
                }
                ActionRow {
                    Button {
                        variant: ButtonVariant::Secondary,
                        onclick: move |_| {
                            let chosen = new_section_type();
                            document.write().panels[panel_index].sections.push(default_section(&chosen));
                        },
                        "Agregar sección"
                    }
                }
            }
        }
        SectionCard { title: "Imágenes".to_owned(), description: None,
            HintText {
                text: "Elige imágenes de la biblioteca de la clínica. La biblioteca admite una imagen en esta versión.".to_owned()
            }
            match library_state.as_ref() {
                Some(Ok(library)) => rsx! {
                    HintText { text: format!("Biblioteca compartida de la clínica: {} de {} imagen utilizada. El logo no ocupa este espacio.", library.quota.used, library.quota.limit) }
                },
                Some(Err(error)) => rsx! { ErrorText { text: error.clone() } },
                None => rsx! { HintText { text: "Cargando biblioteca de imágenes…".to_owned() } },
            }
            if can_upload_image {
                FileField {
                    label: "Subir imagen (JPEG o PNG, máximo 10 MB)".to_owned(),
                    accept: "image/jpeg,image/png".to_owned(),
                    disabled: !sync().online || uploading(),
                    hint: if !sync().online {
                        Some("Subir imágenes requiere conexión. No se encolan imágenes sin conexión.".to_owned())
                    } else {
                        None
                    },
                    on_change: on_upload,
                }
                if !sync().online {
                    Button {
                        variant: ButtonVariant::Secondary,
                        disabled: checking_connection(),
                        loading: checking_connection(),
                        onclick: move |_| {
                            if checking_connection() {
                                return;
                            }
                            checking_connection.set(true);
                            spawn(async move {
                                let status = crate::probe_sync_status().await;
                                let online = status.online;
                                sync.set(status);
                                if online {
                                    upload_error.set(String::new());
                                    library.restart();
                                } else {
                                    upload_error.set("Subir imágenes requiere conexión. No se ha encolado ninguna imagen.".to_owned());
                                }
                                checking_connection.set(false);
                            });
                        },
                        "Comprobar conexión"
                    }
                }
                if uploading() {
                    p { role: "status", "Subiendo imagen…" }
                }
                if !upload_message().is_empty() {
                    p { role: "status", "{upload_message}" }
                }
                if !upload_error().is_empty() {
                    ErrorText { text: upload_error() }
                }
            }
            for index in 0..document().images.len() {
                Card {
                    key: "image-{index}",
                    FormGrid { columns: FormColumns::Two,
                        SelectField {
                            label: "Imagen".to_owned(),
                            value: document().images[index].asset_id.clone().unwrap_or_default(),
                            onchange: move |value: String| {
                                document.write().images[index].asset_id =
                                    if value.is_empty() { None } else { Some(value) };
                            },
                            wide: false,
                            hint: None,
                            error: None,
                            disabled: false,
                            hide_label: false,
                            option { value: "", selected: document().images[index].asset_id.is_none(), "Sin imagen" }
                            for asset in library_rows.iter().filter(|asset| asset.kind == "image" && asset.status == "ready") {
                                option { value: "{asset.id}", selected: document().images[index].asset_id.as_deref() == Some(asset.id.as_str()), "{asset_label(asset)}" }
                            }
                        }
                        TextField {
                            label: "Leyenda".to_owned(),
                            value: document().images[index].caption.clone(),
                            oninput: move |value| {
                                document.write().images[index].caption = value;
                            },
                            placeholder: String::new(),
                            hint: None,
                            error: None,
                            autocomplete: "off".to_owned(),
                            spellcheck: true,
                            required: false,
                            disabled: false,
                            readonly: false,
                            min: None,
                            max: None,
                            step: None,
                            wide: false,
                            hide_label: false,
                        }
                    }
                    ActionRow {
                        Button {
                            variant: ButtonVariant::Danger,
                            onclick: move |_| {
                                document.write().images.remove(index);
                            },
                            "Quitar imagen"
                        }
                    }
                }
            }
            Button {
                variant: ButtonVariant::Secondary,
                onclick: move |_| {
                    let first_image = match library() {
                        Some(Ok(library)) => library
                            .assets
                            .iter()
                            .find(|asset| asset.kind == "image" && asset.status == "ready")
                            .map(|asset| asset.id.clone()),
                        _ => None,
                    };
                    document.write().images.push(ImageSlot {
                        asset_id: first_image,
                        caption: String::new(),
                    });
                },
                "Agregar imagen"
            }
        }
        SectionCard { title: "Medicamentos".to_owned(), description: None,
            for index in 0..document().medications.len() {
                Card {
                    key: "medication-{index}",
                    FormGrid { columns: FormColumns::Two,
                        TextField {
                            label: "Medicamento".to_owned(),
                            value: document().medications[index].name.clone(),
                            oninput: move |value| document.write().medications[index].name = value,
                            placeholder: String::new(),
                            hint: None,
                            error: None,
                            autocomplete: "off".to_owned(),
                            spellcheck: true,
                            required: false,
                            disabled: false,
                            readonly: false,
                            min: None,
                            max: None,
                            step: None,
                            wide: false,
                            hide_label: false,
                        }
                        TextField {
                            label: "Dosis".to_owned(),
                            value: document().medications[index].dose.clone(),
                            oninput: move |value| document.write().medications[index].dose = value,
                            placeholder: String::new(),
                            hint: None,
                            error: None,
                            autocomplete: "off".to_owned(),
                            spellcheck: true,
                            required: false,
                            disabled: false,
                            readonly: false,
                            min: None,
                            max: None,
                            step: None,
                            wide: false,
                            hide_label: false,
                        }
                        TextField {
                            label: "Vía".to_owned(),
                            value: document().medications[index].route.clone(),
                            oninput: move |value| document.write().medications[index].route = value,
                            placeholder: String::new(),
                            hint: None,
                            error: None,
                            autocomplete: "off".to_owned(),
                            spellcheck: true,
                            required: false,
                            disabled: false,
                            readonly: false,
                            min: None,
                            max: None,
                            step: None,
                            wide: false,
                            hide_label: false,
                        }
                        TextField {
                            label: "Frecuencia".to_owned(),
                            value: document().medications[index].frequency.clone(),
                            oninput: move |value| document.write().medications[index].frequency = value,
                            placeholder: String::new(),
                            hint: None,
                            error: None,
                            autocomplete: "off".to_owned(),
                            spellcheck: true,
                            required: false,
                            disabled: false,
                            readonly: false,
                            min: None,
                            max: None,
                            step: None,
                            wide: false,
                            hide_label: false,
                        }
                        TextField {
                            label: "Duración".to_owned(),
                            value: document().medications[index].duration.clone(),
                            oninput: move |value| document.write().medications[index].duration = value,
                            placeholder: String::new(),
                            hint: None,
                            error: None,
                            autocomplete: "off".to_owned(),
                            spellcheck: true,
                            required: false,
                            disabled: false,
                            readonly: false,
                            min: None,
                            max: None,
                            step: None,
                            wide: false,
                            hide_label: false,
                        }
                        TextField {
                            label: "Cantidad".to_owned(),
                            value: document().medications[index].quantity.clone(),
                            oninput: move |value| document.write().medications[index].quantity = value,
                            placeholder: String::new(),
                            hint: None,
                            error: None,
                            autocomplete: "off".to_owned(),
                            spellcheck: false,
                            required: false,
                            disabled: false,
                            readonly: false,
                            min: None,
                            max: None,
                            step: None,
                            wide: false,
                            hide_label: false,
                        }
                        TextField {
                            label: "Cantidad (número)".to_owned(),
                            value: document().medications[index].quantity_number.map(|n| n.to_string()).unwrap_or_default(),
                            oninput: move |value: String| {
                                document.write().medications[index].quantity_number =
                                    value.trim().parse::<i32>().ok();
                            },
                            input_type: "number".to_owned(),
                            placeholder: String::new(),
                            hint: None,
                            error: None,
                            autocomplete: "off".to_owned(),
                            spellcheck: false,
                            required: false,
                            disabled: false,
                            readonly: false,
                            min: None,
                            max: None,
                            step: None,
                            wide: false,
                            hide_label: false,
                        }
                        TextField {
                            label: "Notas".to_owned(),
                            value: document().medications[index].notes.clone(),
                            oninput: move |value| document.write().medications[index].notes = value,
                            placeholder: String::new(),
                            hint: None,
                            error: None,
                            autocomplete: "off".to_owned(),
                            spellcheck: true,
                            required: false,
                            disabled: false,
                            readonly: false,
                            min: None,
                            max: None,
                            step: None,
                            wide: true,
                            hide_label: false,
                        }
                    }
                    ActionRow {
                        Button {
                            variant: ButtonVariant::Danger,
                            onclick: move |_| {
                                document.write().medications.remove(index);
                            },
                            "Quitar medicamento"
                        }
                    }
                }
            }
            Button {
                variant: ButtonVariant::Secondary,
                onclick: move |_| {
                    document.write().medications.push(MedicationBlock::default());
                },
                "Agregar medicamento"
            }
        }
        if !message().is_empty() && message() != "Borrador guardado." {
            ErrorText { text: message() }
        }
        ActionRow {
            Button {
                variant: ButtonVariant::Secondary,
                disabled: saving(),
                loading: saving(),
                onclick: {
                    let template_id = template_id.clone();
                    let owner_type = owner_type.clone();
                    let owner_id = owner_id.clone();
                    let actor_id = actor_id.clone();
                    let base_updated_at = base_updated_at.clone();
                    let base_status = base_status.clone();
                    move |_| {
                        save_document(
                            saving,
                            message,
                            saved_version,
                            template_id.clone(),
                            owner_type.clone(),
                            owner_id.clone(),
                            actor_id.clone(),
                            base_updated_at.clone(),
                            base_status.clone(),
                            margin(),
                            document(),
                            on_saved,
                            on_local_saved,
                        );
                    }
                },
                if saving() { "Guardando..." } else { "Guardar borrador" }
            }
        }
    }
}

pub fn template_theme_margin(theme: Option<&str>) -> u32 {
    theme
        .and_then(|theme| serde_json::from_str::<Value>(theme).ok())
        .and_then(|value| value.get("margin_mm").and_then(Value::as_u64))
        .map(|value| value.clamp(5, 40) as u32)
        .unwrap_or(15)
}

fn asset_label(asset: &api::AssetRow) -> String {
    asset.original_name.clone().unwrap_or_else(|| {
        let id = asset.id.as_str();
        format!("Imagen {}", &id[..id.len().min(8)])
    })
}

#[cfg(test)]
mod pdf_fidelity_pagination_tests {
    use super::*;

    #[test]
    fn online_first_prescriptions_preview_layout_omits_issued_metadata() {
        let mut document = TemplateDocument::default();
        document.letterhead.logo_asset_id = Some("cached-logo".into());
        document.letterhead.doctor_details = "{{doctor.name}} / {{prescription.number}}".into();
        document.panels[0]
            .sections
            .retain(|section| !matches!(section, Section::SignatureQr));
        document.panels[0].sections.push(Section::FreeText {
            title: "{{prescription.date}}".into(),
            text: "{{prescription.time}} {{verification.code}} {{verification.url}}".into(),
        });
        let values = [
            ("doctor.name".into(), "Doctora de prueba".into()),
            ("prescription.number".into(), "654321".into()),
            ("prescription.date".into(), "03-02-2041".into()),
            ("prescription.time".into(), "23:59".into()),
            ("verification.code".into(), "ABCD-EFAB-0123-4567".into()),
            (
                "verification.url".into(),
                "https://example.test/verify/ABCD-EFAB-0123-4567".into(),
            ),
        ];
        let meta = DocumentMeta {
            draft_copy: true,
            rx_number: Some(987654),
            issued_at: Some("2042-09-10 11:12".into()),
            verification_code: Some("issued-code".into()),
            qr_data_url: Some("data:image/png;base64,cached".into()),
        };
        let layout = paginate_document(&document, &values, 15, &[], &meta).unwrap();
        let blocks = &layout.pages[0].panels[0].blocks;
        let text = blocks
            .iter()
            .filter_map(|block| match block {
                LayoutBlock::Text { lines, .. } => Some(lines.join("\n")),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("Doctora de prueba"));
        for omitted in [
            "654321",
            "03-02-2041",
            "23:59",
            "ABCD-EFAB",
            "https://example.test",
            "987654",
            "2042-09-10",
            "issued-code",
        ] {
            assert!(!text.contains(omitted), "{omitted}");
        }
        assert_eq!(layout.logo, Some(LayoutLogo::Placeholder("Logo")));
        assert!(blocks.contains(&LayoutBlock::Qr {
            label: Some("Código QR")
        }));
        assert_eq!(layout.draft_notice, Some("BORRADOR — NO EMITIDO"));
    }

    #[test]
    fn pdf_fidelity_reception_fields_wrap_without_losing_text() {
        let document = TemplateDocument::default();
        let values = LayoutValues {
            entries: &[],
            draft_copy: false,
        };
        let blocks = make_section_blocks(&Section::ReceptionBlock, &document, &values, 137.5, &[]);
        let LayoutBlock::Text { lines, .. } = &blocks[1] else {
            panic!("missing reception fields")
        };
        assert!(lines.len() > 1);
        assert_eq!(lines.concat(), "FIRMA: __________________    N° CÉDULA: __________________    PARENTESCO: __________________");
        let portrait =
            make_section_blocks(&Section::ReceptionBlock, &document, &values, 180.0, &[]);
        let LayoutBlock::Text {
            lines: portrait_lines,
            ..
        } = &portrait[1]
        else {
            panic!("missing reception fields")
        };
        assert!(portrait_lines.len() <= lines.len());
    }

    #[test]
    fn pdf_fidelity_preserves_multpage_text_and_table_cells() {
        let mut document = TemplateDocument::default();
        let text = (0..160)
            .map(|i| format!("línea{i:03}"))
            .collect::<Vec<_>>()
            .join("\n");
        let dose = (0..160)
            .map(|i| format!("dosis{i:03}"))
            .collect::<Vec<_>>()
            .join("\n");
        document.panels[0].sections = vec![
            Section::FreeText {
                title: String::new(),
                text: text.clone(),
            },
            Section::MedicationTable {
                style: MedicationTableStyle::Compact,
                header_captions: medication_table_compact_headers(),
                show_observations: false,
            },
            Section::SignatureQr,
        ];
        let medication = MedicationBlock {
            name: "Medicamento".into(),
            dose: dose.clone(),
            ..Default::default()
        };
        let layout =
            paginate_document(&document, &[], 15, &[medication], &DocumentMeta::default()).unwrap();
        assert!(layout.pages.len() > 2);
        let mut actual_text = Vec::new();
        let mut actual_dose = Vec::new();
        for page in &layout.pages {
            for block in &page.panels[0].blocks {
                match block {
                    LayoutBlock::Text { lines, .. } => actual_text.extend(
                        lines
                            .iter()
                            .filter(|line| line.starts_with("línea"))
                            .cloned(),
                    ),
                    LayoutBlock::Table { rows, .. } => {
                        for row in rows {
                            actual_dose.extend(
                                row.cells[1]
                                    .split('\n')
                                    .filter(|line| !line.is_empty())
                                    .map(str::to_owned),
                            );
                        }
                    }
                    _ => {}
                }
            }
        }
        assert_eq!(actual_text, text.split('\n').collect::<Vec<_>>());
        assert_eq!(actual_dose, dose.split('\n').collect::<Vec<_>>());
    }

    #[test]
    fn pdf_fidelity_rejects_fixed_content_without_room() {
        let mut document = TemplateDocument::default();
        document.letterhead.doctor_details = vec!["Cabecera"; 200].join("\n");
        assert!(paginate_document(&document, &[], 15, &[], &DocumentMeta::default()).is_err());
    }

    #[test]
    fn pdf_fidelity_landscape_panels_continue_independently() {
        let mut document = TemplateDocument::default();
        document.page.orientation = Orientation::Landscape;
        document.page.panel_count = 2;
        let long_word = "á".repeat(4000);
        document.panels = vec![
            Panel {
                title: String::new(),
                sections: vec![Section::FreeText {
                    title: String::new(),
                    text: long_word.clone(),
                }],
            },
            Panel {
                title: String::new(),
                sections: vec![Section::FreeText {
                    title: String::new(),
                    text: "único".into(),
                }],
            },
        ];
        let layout = paginate_document(&document, &[], 15, &[], &DocumentMeta::default()).unwrap();
        assert!(layout.pages.len() > 1);
        let mut left = String::new();
        let mut right = Vec::new();
        for page in &layout.pages {
            for block in &page.panels[0].blocks {
                if let LayoutBlock::Text { lines, .. } = block {
                    left.push_str(&lines.concat());
                }
            }
            for block in &page.panels[1].blocks {
                if let LayoutBlock::Text { lines, .. } = block {
                    right.extend(lines.clone());
                }
            }
        }
        assert_eq!(left, long_word);
        assert_eq!(right, vec!["único"]);
    }
}

#[cfg(test)]
#[test]
fn pdf_fidelity_wrap_preserves_spacing() {
    let text = "  uno  dos\ttres largo";
    assert_eq!(wrap_text(text, 10.0, 9.0).concat(), text);
    assert_eq!(wrap_table_text(text, 18.0, TABLE_BODY_SIZE).concat(), text);
    assert_eq!(wrap_text("a\n\nb\n", 20.0, 9.0), vec!["a", "", "b", ""]);
}
