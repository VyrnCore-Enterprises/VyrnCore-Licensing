//! Order arithmetic. Exact decimals, rounded half away from zero to 2 places.
use rust_decimal::{Decimal, RoundingStrategy};

pub fn round(value: Decimal) -> Decimal {
    value.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
}

pub struct Line {
    pub quantity: i32,
    pub unit_price: Decimal,
    pub vat_rate: Decimal,
}

#[derive(Debug, PartialEq, Eq)]
pub struct LineTotals {
    pub net: Decimal,
    pub discount: Decimal,
    pub tax: Decimal,
}

pub enum Discount {
    None,
    Percent(Decimal),
    Fixed(Decimal),
}

/// Prices exclude VAT. Discounts reduce the taxable amount of each line. A fixed
/// discount is shared in proportion, and the last line absorbs the rounding.
pub fn compute(lines: &[Line], discount: &Discount) -> Vec<LineTotals> {
    let nets: Vec<Decimal> = lines
        .iter()
        .map(|l| round(l.unit_price * Decimal::from(l.quantity)))
        .collect();
    let subtotal: Decimal = nets.iter().sum();
    let mut shared = Decimal::ZERO;
    let mut before = Decimal::ZERO;
    lines
        .iter()
        .zip(&nets)
        .map(|(line, &net)| {
            let discount = match discount {
                Discount::None => Decimal::ZERO,
                Discount::Percent(p) => round(net * *p / Decimal::ONE_HUNDRED),
                Discount::Fixed(amount) if subtotal > Decimal::ZERO => {
                    // Rounding the running total keeps every share within its line.
                    let capped = round(*amount).min(subtotal);
                    before += net;
                    let part = round(capped * before / subtotal) - shared;
                    shared += part;
                    part
                }
                Discount::Fixed(_) => Decimal::ZERO,
            };
            let tax = round((net - discount) * line.vat_rate / Decimal::ONE_HUNDRED);
            LineTotals { net, discount, tax }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Decimal {
        s.parse().unwrap()
    }
    fn line(quantity: i32, price: &str) -> Line {
        Line {
            quantity,
            unit_price: d(price),
            vat_rate: d("22"),
        }
    }

    #[test]
    fn percent_discount_reduces_the_taxable_amount() {
        let out = compute(&[line(3, "19.99")], &Discount::Percent(d("10")));
        assert_eq!(
            out[0],
            LineTotals {
                net: d("59.97"),
                discount: d("6.00"),
                tax: d("11.87")
            }
        );
    }

    #[test]
    fn fixed_discount_is_shared_to_the_cent() {
        let lines = [line(1, "10"), line(1, "10"), line(1, "10")];
        let out = compute(&lines, &Discount::Fixed(d("10")));
        let total: Decimal = out.iter().map(|l| l.discount).sum();
        assert_eq!(total, d("10"));
        assert!(
            out.iter()
                .all(|l| l.discount >= d("3.33") && l.discount <= d("3.34"))
        );
    }

    #[test]
    fn fixed_discount_never_exceeds_the_order() {
        let out = compute(&[line(1, "5"), line(1, "0")], &Discount::Fixed(d("100")));
        assert_eq!(out[0].discount, d("5"));
        assert_eq!(out[1].discount, d("0"));
        assert_eq!(out[0].tax, d("0"));
    }

    #[test]
    fn midpoints_round_away_from_zero() {
        assert_eq!(round(d("0.125")), d("0.13"));
        assert_eq!(round(d("2.345")), d("2.35"));
    }
}
