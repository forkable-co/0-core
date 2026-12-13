//! Pure Australian claiming, explicit AU 10% GST math, pre-claim validation, configurable
//! award-pay previews, and export formatters (NDIS bulk, Support at Home, CHSP DEX, Xero,
//! MYOB, and QuickBooks).
//!
//! Strictly isolated from New Zealand GMS/subsidy and NZ 15% GST calculations.
//! Never hardcodes statutory NDIS Price Guide or SCHADS Award rates — all rates and award
//! profiles are versioned, provider-configurable inputs with explicit provenance.
use crate::Result;
use crate::model::{Program, invalid};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GstTreatment {
    GstFree,
    Gst10Inclusive,
    Gst10Exclusive,
}

impl GstTreatment {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::GstFree => "gst_free",
            Self::Gst10Inclusive => "gst_10_inclusive",
            Self::Gst10Exclusive => "gst_10_exclusive",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "gst_free" => Ok(Self::GstFree),
            "gst_10_inclusive" => Ok(Self::Gst10Inclusive),
            "gst_10_exclusive" => Ok(Self::Gst10Exclusive),
            _ => Err(invalid(
                "gst_treatment must be gst_free, gst_10_inclusive, or gst_10_exclusive",
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimAdapterTarget {
    NdisBulkCsv,
    NdisPlanManagedInvoice,
    NdisSelfManagedStatement,
    SupportAtHomeBatch,
    ChspDexExport,
}

impl ClaimAdapterTarget {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NdisBulkCsv => "ndis_bulk_csv",
            Self::NdisPlanManagedInvoice => "ndis_plan_managed_invoice",
            Self::NdisSelfManagedStatement => "ndis_self_managed_statement",
            Self::SupportAtHomeBatch => "support_at_home_batch",
            Self::ChspDexExport => "chsp_dex_export",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "ndis_bulk_csv" => Ok(Self::NdisBulkCsv),
            "ndis_plan_managed_invoice" => Ok(Self::NdisPlanManagedInvoice),
            "ndis_self_managed_statement" => Ok(Self::NdisSelfManagedStatement),
            "support_at_home_batch" => Ok(Self::SupportAtHomeBatch),
            "chsp_dex_export" => Ok(Self::ChspDexExport),
            _ => Err(invalid("invalid adapter_target")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountingExportFormat {
    AdapterCsv,
    XeroCsv,
    MyobCsv,
    QuickbooksCsv,
    Json,
}

impl AccountingExportFormat {
    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "adapter_csv" | "csv" => Ok(Self::AdapterCsv),
            "xero_csv" | "xero" => Ok(Self::XeroCsv),
            "myob_csv" | "myob" => Ok(Self::MyobCsv),
            "quickbooks_csv" | "quickbooks" => Ok(Self::QuickbooksCsv),
            "json" => Ok(Self::Json),
            _ => Err(invalid(
                "format must be adapter_csv, xero_csv, myob_csv, quickbooks_csv, or json",
            )),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuRateItem {
    pub id: Uuid,
    pub program: Program,
    pub item_code: String,
    pub description: String,
    pub unit: String,
    pub unit_rate_cents: i64,
    pub price_limit_cents: i64,
    pub gst_treatment: GstTreatment,
    pub version_label: String,
    pub provenance: String,
    pub effective_from: String,
    pub effective_to: Option<String>,
    pub active: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuAwardProfile {
    pub id: Uuid,
    pub name: String,
    pub provenance: String,
    pub base_hourly_cents: i64,
    pub evening_multiplier_bps: i32,
    pub saturday_multiplier_bps: i32,
    pub sunday_multiplier_bps: i32,
    pub km_allowance_cents: i64,
    pub active: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuClaimLineView {
    pub id: Uuid,
    pub batch_id: Uuid,
    pub timesheet_id: Option<Uuid>,
    pub client_id: Option<Uuid>,
    pub rate_item_id: Option<Uuid>,
    pub item_code: String,
    pub description: String,
    pub quantity_hundredths: i32,
    pub unit_rate_cents: i64,
    pub subtotal_cents: i64,
    pub gst_cents: i64,
    pub total_cents: i64,
    pub validation_errors: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuClaimBatchView {
    pub id: Uuid,
    pub program: Program,
    pub adapter_target: ClaimAdapterTarget,
    pub batch_reference: String,
    pub status: String,
    pub total_cents: i64,
    pub total_gst_cents: i64,
    pub line_count: i32,
    pub error_count: usize,
    pub created_by: String,
    pub created_at: String,
    pub lines: Vec<AuClaimLineView>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PayPreviewRow {
    pub timesheet_id: Uuid,
    pub worker_name: String,
    pub shift_title: String,
    pub actual_minutes: i32,
    pub travel_km: f64,
    pub base_pay_cents: i64,
    pub travel_allowance_cents: i64,
    pub total_preview_cents: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PayRunPreview {
    pub profile_name: String,
    pub provenance: String,
    pub total_preview_cents: i64,
    pub rows: Vec<PayPreviewRow>,
    pub disclaimer: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuOpsDashboard {
    pub country: String,
    pub currency: String,
    pub active_clients: i64,
    pub total_remaining_budget_cents: i64,
    pub delivered_minutes: i64,
    pub claimed_minutes: i64,
    pub unclaimed_approved_timesheets: i64,
    pub pending_exception_timesheets: i64,
    pub expired_credentials: i64,
    pub expiring_credentials: i64,
    pub open_incidents: i64,
    pub plain_english_answer: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewRateItemInput {
    pub program: Program,
    pub item_code: String,
    pub description: String,
    pub unit: Option<String>,
    pub unit_rate_cents: i64,
    pub price_limit_cents: i64,
    pub gst_treatment: GstTreatment,
    pub version_label: String,
    pub provenance: String,
    pub effective_from: String,
    pub effective_to: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewAwardProfileInput {
    pub name: String,
    pub provenance: String,
    pub base_hourly_cents: i64,
    pub evening_multiplier_bps: Option<i32>,
    pub saturday_multiplier_bps: Option<i32>,
    pub sunday_multiplier_bps: Option<i32>,
    pub km_allowance_cents: Option<i64>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GenerateClaimBatchInput {
    pub program: Program,
    pub adapter_target: ClaimAdapterTarget,
    pub rate_item_id: Uuid,
    pub timesheet_ids: Vec<Uuid>,
    pub batch_reference: Option<String>,
}

/// Exact integer-cent calculation for Australian 10% GST treatments.
/// `quantity_hundredths` is in hundredths of a unit (e.g., 150 = 1.50 hours).
pub fn compute_au_line_totals(
    quantity_hundredths: i32,
    unit_rate_cents: i64,
    gst_treatment: GstTreatment,
) -> (i64, i64, i64) {
    let gross = (i64::from(quantity_hundredths.max(0)) * unit_rate_cents.max(0) + 50) / 100;
    match gst_treatment {
        GstTreatment::GstFree => (gross, 0, gross),
        GstTreatment::Gst10Exclusive => {
            let gst = (gross + 5) / 10;
            (gross, gst, gross + gst)
        }
        GstTreatment::Gst10Inclusive => {
            let gst = (gross + 5) / 11;
            (gross - gst, gst, gross)
        }
    }
}

/// Pre-claim validation checks for an Australian care claim line.
/// Budget position for a claim line, as seen after accounting for earlier lines in the same
/// batch. Modelled explicitly so a client that has an agreement but no configured budget line
/// fails closed rather than silently skipping the budget check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BudgetAvailability {
    /// The timesheet is not tied to a client, so per-client budget enforcement does not apply.
    NotApplicable,
    /// The client has an active agreement but no budget line configured for this program.
    NoBudgetConfigured,
    /// Remaining budget in cents, already net of earlier lines for this client in the batch.
    Remaining(i64),
}

pub fn validate_claim_line(
    unit_rate_cents: i64,
    price_limit_cents: i64,
    has_active_agreement: bool,
    budget: BudgetAvailability,
    line_total_cents: i64,
    already_claimed: bool,
) -> Vec<String> {
    let mut errors = Vec::new();
    if unit_rate_cents > price_limit_cents {
        errors.push(format!(
            "Rate ({unit_rate_cents}c) exceeds configured price limit ({price_limit_cents}c)"
        ));
    }
    if !has_active_agreement {
        errors.push("Client has no active service agreement for this program".into());
    }
    match budget {
        BudgetAvailability::NotApplicable => {}
        BudgetAvailability::NoBudgetConfigured => {
            errors.push("Client has no configured budget line for this program".into());
        }
        BudgetAvailability::Remaining(rem) if line_total_cents > rem => {
            errors.push(format!(
                "Claim line ({line_total_cents}c) exceeds remaining client budget ({rem}c)"
            ));
        }
        BudgetAvailability::Remaining(_) => {}
    }
    if already_claimed {
        errors.push("Timesheet was already included in a prior claim batch".into());
    }
    errors
}

/// Compute an award-pay preview for one approved timesheet using provider-configured rules,
/// applying Saturday, Sunday, or evening (20:00–06:00) penalty multipliers from `starts_at`.
pub fn preview_timesheet_pay(
    actual_minutes: i32,
    travel_km: f64,
    weekday: time::Weekday,
    start_hour: u8,
    profile: &AuAwardProfile,
) -> (i64, i64, i64) {
    let multiplier_bps: i64 = match weekday {
        time::Weekday::Saturday => i64::from(profile.saturday_multiplier_bps),
        time::Weekday::Sunday => i64::from(profile.sunday_multiplier_bps),
        _ if !(6..20).contains(&start_hour) => i64::from(profile.evening_multiplier_bps),
        _ => 10_000,
    };
    let effective_hourly = (profile.base_hourly_cents * multiplier_bps + 5_000) / 10_000;
    let base_pay = (i64::from(actual_minutes.max(0)) * effective_hourly + 30) / 60;
    let km_cents = (travel_km.max(0.0) * (profile.km_allowance_cents as f64)).round() as i64;
    (base_pay, km_cents, base_pay + km_cents)
}

fn csv_cell(s: &str) -> String {
    // Defend against spreadsheet formula injection: a cell beginning with =, +, -, @, tab or
    // CR is evaluated as a formula by Excel/Sheets when the export is opened, so neutralise it
    // with a leading apostrophe before applying ordinary CSV quoting.
    let guarded = if s
        .chars()
        .next()
        .is_some_and(|c| matches!(c, '=' | '+' | '-' | '@' | '\t' | '\r'))
    {
        format!("'{s}")
    } else {
        s.to_string()
    };
    if guarded.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", guarded.replace('"', "\"\""))
    } else {
        guarded
    }
}

fn cents_str(c: i64) -> String {
    let sign = if c < 0 { "-" } else { "" };
    let abs = c.unsigned_abs();
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

/// Export a validated AU claim batch in the requested funder adapter or accounting CSV/JSON format.
pub fn format_claim_export(format: AccountingExportFormat, batch: &AuClaimBatchView) -> String {
    match format {
        AccountingExportFormat::Json => {
            serde_json::to_string_pretty(batch).unwrap_or_else(|_| "{}".into())
        }
        AccountingExportFormat::XeroCsv => {
            let mut out = String::from(
                "InvoiceNumber,ContactName,ItemCode,Description,Quantity,UnitAmount,TaxAmount,Total,Currency\n",
            );
            for l in &batch.lines {
                out.push_str(&format!(
                    "{},{},{},{},{},{},{},{},AUD\n",
                    csv_cell(&batch.batch_reference),
                    csv_cell(batch.program.label()),
                    csv_cell(&l.item_code),
                    csv_cell(&l.description),
                    cents_str(i64::from(l.quantity_hundredths)),
                    cents_str(l.unit_rate_cents),
                    cents_str(l.gst_cents),
                    cents_str(l.total_cents),
                ));
            }
            out
        }
        AccountingExportFormat::MyobCsv => {
            let mut out = String::from(
                "CoLastName,InvoiceNo,ItemNumber,Description,Quantity,Price,GSTAmount,IncTaxTotal,CurrencyCode\n",
            );
            for l in &batch.lines {
                out.push_str(&format!(
                    "{},{},{},{},{},{},{},{},AUD\n",
                    csv_cell(batch.program.label()),
                    csv_cell(&batch.batch_reference),
                    csv_cell(&l.item_code),
                    csv_cell(&l.description),
                    cents_str(i64::from(l.quantity_hundredths)),
                    cents_str(l.unit_rate_cents),
                    cents_str(l.gst_cents),
                    cents_str(l.total_cents),
                ));
            }
            out
        }
        AccountingExportFormat::QuickbooksCsv => {
            let mut out = String::from(
                "InvoiceNo,Customer,ProductService,Description,Qty,Rate,Tax,Amount,Currency\n",
            );
            for l in &batch.lines {
                out.push_str(&format!(
                    "{},{},{},{},{},{},{},{},AUD\n",
                    csv_cell(&batch.batch_reference),
                    csv_cell(batch.program.label()),
                    csv_cell(&l.item_code),
                    csv_cell(&l.description),
                    cents_str(i64::from(l.quantity_hundredths)),
                    cents_str(l.unit_rate_cents),
                    cents_str(l.gst_cents),
                    cents_str(l.total_cents),
                ));
            }
            out
        }
        AccountingExportFormat::AdapterCsv => {
            let header = match batch.adapter_target {
                ClaimAdapterTarget::ChspDexExport => {
                    "BatchRef,Program,ServiceTypeCode,SessionDescription,HoursOrUnits,UnitRateAUD,GSTAUD,TotalAUD,ValidationIssues\n"
                }
                _ => {
                    "BatchRef,Adapter,SupportItemCode,Description,Quantity,UnitRateAUD,GSTAUD,TotalAUD,ValidationIssues\n"
                }
            };
            let mut out = String::from(header);
            for l in &batch.lines {
                out.push_str(&format!(
                    "{},{},{},{},{},{},{},{},{}\n",
                    csv_cell(&batch.batch_reference),
                    csv_cell(batch.adapter_target.as_str()),
                    csv_cell(&l.item_code),
                    csv_cell(&l.description),
                    cents_str(i64::from(l.quantity_hundredths)),
                    cents_str(l.unit_rate_cents),
                    cents_str(l.gst_cents),
                    cents_str(l.total_cents),
                    csv_cell(&l.validation_errors.join("; ")),
                ));
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn au_gst_10_percent_and_gst_free_are_exact_in_cents() {
        assert_eq!(
            compute_au_line_totals(200, 6500, GstTreatment::GstFree),
            (13000, 0, 13000)
        );
        assert_eq!(
            compute_au_line_totals(100, 10000, GstTreatment::Gst10Exclusive),
            (10000, 1000, 11000)
        );
        assert_eq!(
            compute_au_line_totals(100, 11000, GstTreatment::Gst10Inclusive),
            (10000, 1000, 11000)
        );
    }

    #[test]
    fn pre_claim_validation_catches_price_limit_budget_agreement_and_duplicate() {
        let errs = validate_claim_line(
            7000,
            6500,
            false,
            BudgetAvailability::Remaining(5000),
            7000,
            true,
        );
        assert_eq!(errs.len(), 4);

        let clean = validate_claim_line(
            6000,
            6500,
            true,
            BudgetAvailability::Remaining(10000),
            6000,
            false,
        );
        assert!(clean.is_empty());

        // A client with an agreement but no configured budget line fails closed.
        let no_budget = validate_claim_line(
            6000,
            6500,
            true,
            BudgetAvailability::NoBudgetConfigured,
            6000,
            false,
        );
        assert_eq!(no_budget.len(), 1);

        // A non-client timesheet skips the budget check.
        let not_applicable = validate_claim_line(
            6000,
            6500,
            true,
            BudgetAvailability::NotApplicable,
            6000,
            false,
        );
        assert!(not_applicable.is_empty());
    }

    #[test]
    fn csv_cell_neutralises_formula_injection() {
        assert_eq!(csv_cell("=1+1"), "'=1+1");
        assert_eq!(csv_cell("@SUM(A1)"), "'@SUM(A1)");
        assert_eq!(csv_cell("-3"), "'-3");
        assert_eq!(csv_cell("+1,2"), "\"'+1,2\"");
        assert_eq!(csv_cell("Normal text"), "Normal text");
        assert_eq!(csv_cell("has,comma"), "\"has,comma\"");
    }

    #[test]
    fn award_pay_preview_applies_weekend_and_evening_multipliers() {
        let profile = AuAwardProfile {
            id: Uuid::new_v4(),
            name: "SCHADS L2.1".into(),
            provenance: "Provider-configured".into(),
            base_hourly_cents: 4000,
            evening_multiplier_bps: 11250,
            saturday_multiplier_bps: 15000,
            sunday_multiplier_bps: 20000,
            km_allowance_cents: 100,
            active: true,
        };
        assert_eq!(
            preview_timesheet_pay(60, 0.0, time::Weekday::Monday, 10, &profile),
            (4000, 0, 4000)
        );
        assert_eq!(
            preview_timesheet_pay(60, 0.0, time::Weekday::Monday, 21, &profile),
            (4500, 0, 4500)
        );
        assert_eq!(
            preview_timesheet_pay(60, 0.0, time::Weekday::Saturday, 10, &profile),
            (6000, 0, 6000)
        );
        assert_eq!(
            preview_timesheet_pay(60, 5.0, time::Weekday::Sunday, 10, &profile),
            (8000, 500, 8500)
        );
    }

    #[test]
    fn accounting_exports_emit_xero_myob_and_quickbooks_headers() {
        let batch = AuClaimBatchView {
            id: Uuid::new_v4(),
            program: Program::Ndis,
            adapter_target: ClaimAdapterTarget::NdisBulkCsv,
            batch_reference: "AU-BATCH-001".into(),
            status: "validated".into(),
            total_cents: 13000,
            total_gst_cents: 0,
            line_count: 1,
            error_count: 0,
            created_by: "finance".into(),
            created_at: "2026-12-10T00:00:00Z".into(),
            lines: vec![AuClaimLineView {
                id: Uuid::new_v4(),
                batch_id: Uuid::new_v4(),
                timesheet_id: None,
                client_id: None,
                rate_item_id: None,
                item_code: "01_011_0107_1_1".into(),
                description: "Assistance with Self-Care".into(),
                quantity_hundredths: 200,
                unit_rate_cents: 6500,
                subtotal_cents: 13000,
                gst_cents: 0,
                total_cents: 13000,
                validation_errors: vec![],
            }],
        };
        assert!(
            format_claim_export(AccountingExportFormat::XeroCsv, &batch)
                .starts_with("InvoiceNumber,")
        );
        assert!(
            format_claim_export(AccountingExportFormat::MyobCsv, &batch).starts_with("CoLastName,")
        );
        assert!(
            format_claim_export(AccountingExportFormat::QuickbooksCsv, &batch)
                .starts_with("InvoiceNo,")
        );
    }
}
