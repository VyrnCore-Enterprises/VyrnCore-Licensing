//! The boundary with payment providers. Payments recorded by hand are "manual". A
//! provider adapter verifies the signature of its notification and translates it into a
//! [`ProviderEvent`]; `apply_event` does the rest.
//! Card numbers and security codes never pass through Commerce.
use rust_decimal::Decimal;

pub trait PaymentProvider: Send + Sync {
    /// Stored on payments and processed events, e.g. "stripe".
    fn name(&self) -> &'static str;

    /// Must reject a notification whose signature or timestamp is not valid.
    /// `None` for a genuine notification that changes nothing here.
    fn verify(
        &self,
        signature: &str,
        body: &[u8],
    ) -> Result<Option<ProviderEvent>, InvalidNotification>;
}

#[derive(Debug)]
pub struct InvalidNotification;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventOutcome {
    Paid,
    Failed,
    /// A delayed method: the customer is done, the money is not in yet.
    Processing,
}

#[derive(Debug, Clone)]
pub struct ProviderEvent {
    /// Unique per notification: a repeated one is ignored.
    pub event_id: String,
    /// The provider's id of the payment.
    pub reference: String,
    pub outcome: EventOutcome,
    pub amount: Decimal,
    pub currency: String,
}
