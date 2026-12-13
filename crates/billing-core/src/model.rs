//! Billing domain (accounts-spec §2, modernised). One polymorphic `trans` table discriminated by
//! `tran_type` (I invoice / P payment / C credit / R refund), signed `amt_unres` running balance,
//! invoice detail in `inv_line`, and header-level payment↔invoice `allocation`. The account holder is
//! the patient for now (family/`AcHolder` accounts are deferred).

use rust_decimal::Decimal;
use time::Date;
use uuid::Uuid;

/// A master financial transaction (`Trans`). `amount` and `amt_unres` are signed and GST-inclusive
/// (invoices positive, payments/credits negative).
#[derive(Clone, Debug)]
pub struct Transaction {
    pub id: Uuid,
    pub reference_no: i64,
    /// `I` | `P` | `C` | `R`.
    pub tran_type: String,
    pub amount: Decimal,
    pub amt_unres: Decimal,
    pub tran_method: Option<String>,
    pub acholder_id: Uuid,
    pub patient_id: Uuid,
    pub provider_id: Option<Uuid>,
    pub when_trans: Date,
}

/// An invoice service line (`InvLine`). `amount` is patient-payable = `copay(fee, subsidy)` × qty.
#[derive(Clone, Debug)]
pub struct InvoiceLine {
    pub id: Uuid,
    pub trans_id: Uuid,
    pub service_code: String,
    pub description: Option<String>,
    pub fee: Decimal,
    pub subsidy: Decimal,
    pub amount: Decimal,
    pub qty: i32,
    pub amt_unres: Decimal,
}

/// Input for a new invoice line.
#[derive(Clone, Debug)]
pub struct NewLine {
    pub service_code: String,
    pub description: Option<String>,
    pub fee: Decimal,
    pub subsidy: Decimal,
    pub qty: i32,
}
