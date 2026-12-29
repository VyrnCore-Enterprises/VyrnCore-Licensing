-- Phase 4: the paid periods of each subscription, the history behind MRR and churn.
CREATE TABLE commerce.subscription_periods (
    id              bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    subscription_id uuid NOT NULL REFERENCES commerce.subscriptions (id),
    starts_at       timestamptz NOT NULL,
    ends_at         timestamptz NOT NULL,
    currency        char(3) NOT NULL CHECK (currency IN ('EUR', 'USD', 'GBP', 'CHF')),
    -- Recurring price per month, VAT and one-off coupons excluded.
    monthly_amount  numeric(19,6) NOT NULL CHECK (monthly_amount >= 0),
    CHECK (ends_at >= starts_at)
);
CREATE INDEX subscription_periods_idx ON commerce.subscription_periods (subscription_id, starts_at);

-- What can be known about periods paid before this table existed: the current one.
INSERT INTO commerce.subscription_periods
    (subscription_id, starts_at, ends_at, currency, monthly_amount)
SELECT s.id, s.current_period_start,
       CASE WHEN s.status IN ('cancelled', 'expired')
            THEN GREATEST(s.current_period_start, LEAST(s.current_period_end, s.updated_at))
            ELSE s.current_period_end END,
       s.currency,
       s.unit_price * s.quantity / (p.interval_count * CASE p.billing WHEN 'year' THEN 12 ELSE 1 END)
  FROM commerce.subscriptions s JOIN commerce.pricing_plans p ON p.id = s.plan_id
 WHERE s.periods_paid > 0;

GRANT SELECT, INSERT ON commerce.subscription_periods TO commerce_app;
GRANT UPDATE (ends_at) ON commerce.subscription_periods TO commerce_app;
