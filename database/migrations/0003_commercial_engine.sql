-- Phase 3: subscriptions, payments, licences, entitlements, contracts.

CREATE TABLE commerce.subscriptions (
    id                   uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    customer_id          uuid NOT NULL REFERENCES commerce.customers (id),
    product_id           uuid NOT NULL REFERENCES commerce.products (id),
    plan_id              uuid NOT NULL REFERENCES commerce.pricing_plans (id),
    -- A plan change takes effect with the next renewal (no proration).
    pending_plan_id      uuid REFERENCES commerce.pricing_plans (id),
    currency             char(3) NOT NULL CHECK (currency IN ('EUR', 'USD', 'GBP', 'CHF')),
    quantity             integer NOT NULL CHECK (quantity BETWEEN 1 AND 100000),
    -- Agreed price: renewals use it even if the list price changes.
    unit_price           numeric(19,4) NOT NULL CHECK (unit_price >= 0),
    payment_method       text NOT NULL CHECK (payment_method IN ('bank_transfer', 'card', 'cash', 'other')),
    status               text NOT NULL CHECK (status IN
                           ('trialing', 'active', 'past_due', 'suspended', 'cancelled', 'expired')),
    auto_renew           boolean NOT NULL DEFAULT true,
    trial                boolean NOT NULL DEFAULT false,
    -- Period end = anchor + periods_paid billing intervals (no month-end drift).
    anchor               timestamptz NOT NULL,
    periods_paid         integer NOT NULL CHECK (periods_paid >= 0),
    current_period_start timestamptz NOT NULL,
    current_period_end   timestamptz NOT NULL,
    origin_order_id      uuid REFERENCES commerce.orders (id),
    created_at           timestamptz NOT NULL DEFAULT now(),
    updated_at           timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX subscriptions_customer_idx ON commerce.subscriptions (customer_id);
CREATE INDEX subscriptions_due_idx ON commerce.subscriptions (current_period_end)
    WHERE status IN ('trialing', 'active', 'past_due');
-- One free trial per customer and product.
CREATE UNIQUE INDEX subscriptions_trial_key
    ON commerce.subscriptions (customer_id, product_id) WHERE trial;
CREATE TRIGGER subscriptions_updated_at BEFORE UPDATE ON commerce.subscriptions
    FOR EACH ROW EXECUTE FUNCTION commerce.set_updated_at();

CREATE TABLE commerce.subscription_events (
    id              bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    subscription_id uuid NOT NULL REFERENCES commerce.subscriptions (id),
    event           text NOT NULL,
    actor           uuid REFERENCES commerce.users (id),
    occurred_at     timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX subscription_events_idx ON commerce.subscription_events (subscription_id);

-- Orders may now be created by the system (renewals).
ALTER TABLE commerce.orders
    ALTER COLUMN created_by DROP NOT NULL,
    ADD COLUMN subscription_id  uuid REFERENCES commerce.subscriptions (id),
    ADD COLUMN provisioned_at   timestamptz,
    ADD COLUMN deprovisioned_at timestamptz;
CREATE INDEX orders_subscription_idx ON commerce.orders (subscription_id);
ALTER TABLE commerce.order_status_history ALTER COLUMN changed_by DROP NOT NULL;

-- No card data is ever stored: only the method and the provider's reference.
CREATE TABLE commerce.payments (
    id                 uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    order_id           uuid NOT NULL REFERENCES commerce.orders (id),
    amount             numeric(19,4) NOT NULL CHECK (amount > 0),
    currency           char(3) NOT NULL CHECK (currency IN ('EUR', 'USD', 'GBP', 'CHF')),
    method             text NOT NULL CHECK (method IN ('bank_transfer', 'card', 'cash', 'other')),
    status             text NOT NULL CHECK (status IN ('pending', 'succeeded', 'failed')),
    provider           text NOT NULL DEFAULT 'manual',
    provider_reference text NOT NULL DEFAULT '' CHECK (length(provider_reference) <= 200),
    idempotency_key    text UNIQUE,
    created_by         uuid REFERENCES commerce.users (id),
    created_at         timestamptz NOT NULL DEFAULT now(),
    settled_at         timestamptz
);
CREATE INDEX payments_order_idx ON commerce.payments (order_id);
CREATE UNIQUE INDEX payments_reference_key
    ON commerce.payments (provider, provider_reference) WHERE provider_reference <> '';

CREATE TABLE commerce.refunds (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    payment_id      uuid NOT NULL REFERENCES commerce.payments (id),
    amount          numeric(19,4) NOT NULL CHECK (amount > 0),
    reason          text NOT NULL CHECK (length(reason) BETWEEN 1 AND 500),
    idempotency_key text NOT NULL UNIQUE,
    created_by      uuid NOT NULL REFERENCES commerce.users (id),
    created_at      timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX refunds_payment_idx ON commerce.refunds (payment_id);

-- Provider notifications already processed (replay protection).
CREATE TABLE commerce.webhook_events (
    provider    text NOT NULL,
    event_id    text NOT NULL,
    received_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (provider, event_id)
);

CREATE TABLE commerce.licenses (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    customer_id     uuid NOT NULL REFERENCES commerce.customers (id),
    product_id      uuid NOT NULL REFERENCES commerce.products (id),
    order_id        uuid REFERENCES commerce.orders (id),
    subscription_id uuid REFERENCES commerce.subscriptions (id),
    -- SHA-256 of the key; the key itself is shown once and never stored.
    key_hash        text UNIQUE,
    key_hint        text NOT NULL DEFAULT '',
    status          text NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'suspended', 'revoked')),
    revoked_reason  text NOT NULL DEFAULT '' CHECK (length(revoked_reason) <= 500),
    max_activations integer NOT NULL CHECK (max_activations BETWEEN 1 AND 100000),
    expires_at      timestamptz,
    created_at      timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX licenses_customer_idx ON commerce.licenses (customer_id);

CREATE TABLE commerce.license_activations (
    id             uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    license_id     uuid NOT NULL REFERENCES commerce.licenses (id),
    device_id      text NOT NULL CHECK (length(device_id) BETWEEN 8 AND 128),
    device_name    text NOT NULL DEFAULT '' CHECK (length(device_name) <= 100),
    activated_at   timestamptz NOT NULL DEFAULT now(),
    last_seen_at   timestamptz NOT NULL DEFAULT now(),
    deactivated_at timestamptz
);
CREATE UNIQUE INDEX license_activations_device_key
    ON commerce.license_activations (license_id, device_id) WHERE deactivated_at IS NULL;

CREATE TABLE commerce.license_events (
    id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    license_id  uuid NOT NULL REFERENCES commerce.licenses (id),
    event       text NOT NULL,
    occurred_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX license_events_idx ON commerce.license_events (license_id);

-- Features a product grants. Every product also grants the implicit "access".
CREATE TABLE commerce.entitlements (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    product_id  uuid NOT NULL REFERENCES commerce.products (id),
    key         text NOT NULL CHECK (key ~ '^[a-z][a-z0-9_.]{1,63}$' AND key <> 'access'),
    name        text NOT NULL CHECK (length(btrim(name)) BETWEEN 1 AND 100),
    -- NULL: an on/off feature. Otherwise the limit per unit bought.
    limit_value integer CHECK (limit_value > 0),
    active      boolean NOT NULL DEFAULT true,
    UNIQUE (product_id, key)
);

CREATE TABLE commerce.entitlement_assignments (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    customer_id     uuid NOT NULL REFERENCES commerce.customers (id),
    product_id      uuid NOT NULL REFERENCES commerce.products (id),
    feature_key     text NOT NULL,
    limit_value     bigint CHECK (limit_value > 0),
    source          text NOT NULL CHECK (source IN ('order', 'subscription', 'manual')),
    order_id        uuid REFERENCES commerce.orders (id),
    subscription_id uuid REFERENCES commerce.subscriptions (id),
    valid_from      timestamptz NOT NULL DEFAULT now(),
    valid_until     timestamptz,
    revoked_at      timestamptz
);
CREATE INDEX entitlement_assignments_lookup_idx
    ON commerce.entitlement_assignments (customer_id, product_id, feature_key);

-- Effective state, derived in one place so nothing has to be kept in sync.
CREATE VIEW commerce.license_state AS
SELECT l.id,
       CASE WHEN l.status <> 'active' THEN l.status
            WHEN s.status = 'suspended' THEN 'suspended'
            WHEN s.status IN ('past_due', 'cancelled', 'expired') THEN 'expired'
            WHEN COALESCE(s.current_period_end, l.expires_at) <= now() THEN 'expired'
            ELSE 'active' END AS state,
       COALESCE(s.current_period_end, l.expires_at) AS valid_until
  FROM commerce.licenses l
  LEFT JOIN commerce.subscriptions s ON s.id = l.subscription_id;

CREATE VIEW commerce.entitlement_state AS
SELECT a.id,
       a.revoked_at IS NULL AND a.valid_from <= now()
         AND (s.id IS NULL OR s.status IN ('trialing', 'active'))
         AND COALESCE(s.current_period_end, a.valid_until, 'infinity') > now() AS valid,
       COALESCE(s.current_period_end, a.valid_until) AS valid_until
  FROM commerce.entitlement_assignments a
  LEFT JOIN commerce.subscriptions s ON s.id = a.subscription_id;

CREATE SEQUENCE commerce.contract_number_seq;

CREATE TABLE commerce.contracts (
    id             uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    number         text NOT NULL UNIQUE,
    customer_id    uuid NOT NULL REFERENCES commerce.customers (id),
    product_id     uuid REFERENCES commerce.products (id),
    title          text NOT NULL CHECK (length(btrim(title)) BETWEEN 1 AND 200),
    terms          text NOT NULL DEFAULT '' CHECK (length(terms) <= 20000),
    starts_on      date NOT NULL,
    ends_on        date,
    value          numeric(19,4) CHECK (value >= 0),
    currency       char(3) NOT NULL CHECK (currency IN ('EUR', 'USD', 'GBP', 'CHF')),
    status         text NOT NULL CHECK (status IN ('draft', 'active', 'terminated')),
    auto_renew     boolean NOT NULL DEFAULT false,
    renewal_months integer NOT NULL DEFAULT 12 CHECK (renewal_months BETWEEN 1 AND 120),
    version        integer NOT NULL DEFAULT 1,
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now(),
    CHECK (ends_on IS NULL OR ends_on >= starts_on),
    CHECK (NOT auto_renew OR ends_on IS NOT NULL)
);
CREATE INDEX contracts_customer_idx ON commerce.contracts (customer_id);
CREATE TRIGGER contracts_updated_at BEFORE UPDATE ON commerce.contracts
    FOR EACH ROW EXECUTE FUNCTION commerce.set_updated_at();

CREATE TABLE commerce.contract_revisions (
    contract_id uuid NOT NULL REFERENCES commerce.contracts (id),
    revision    integer NOT NULL,
    snapshot    jsonb NOT NULL,
    note        text NOT NULL,
    changed_by  uuid REFERENCES commerce.users (id),
    changed_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (contract_id, revision)
);

CREATE TABLE commerce.contract_assets (
    id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    contract_id  uuid NOT NULL REFERENCES commerce.contracts (id),
    file_name    text NOT NULL CHECK (length(file_name) BETWEEN 1 AND 200),
    content_type text NOT NULL,
    size_bytes   integer NOT NULL CHECK (size_bytes > 0),
    sha256       text NOT NULL,
    uploaded_by  uuid NOT NULL REFERENCES commerce.users (id),
    created_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX contract_assets_idx ON commerce.contract_assets (contract_id);

-- Least privilege: nothing here can be deleted; financial amounts cannot be rewritten.
GRANT UPDATE (provisioned_at, deprovisioned_at) ON commerce.orders TO commerce_app;
GRANT SELECT, INSERT, UPDATE ON
    commerce.subscriptions, commerce.licenses, commerce.license_activations,
    commerce.entitlements, commerce.entitlement_assignments, commerce.contracts
    TO commerce_app;
GRANT SELECT, INSERT ON
    commerce.subscription_events, commerce.payments, commerce.refunds, commerce.webhook_events,
    commerce.license_events, commerce.contract_revisions, commerce.contract_assets
    TO commerce_app;
GRANT UPDATE (status, provider_reference, settled_at) ON commerce.payments TO commerce_app;
GRANT SELECT ON commerce.license_state, commerce.entitlement_state TO commerce_app;
GRANT USAGE ON SEQUENCE commerce.contract_number_seq TO commerce_app;
