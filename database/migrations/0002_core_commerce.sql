-- Phase 2: catalogue, pricing, customers, orders.

CREATE TABLE commerce.product_categories (
    id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    name       text NOT NULL CHECK (length(btrim(name)) BETWEEN 1 AND 100),
    parent_id  uuid REFERENCES commerce.product_categories (id),
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX product_categories_name_key ON commerce.product_categories (lower(name));

CREATE TABLE commerce.products (
    id                uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    sku               text NOT NULL UNIQUE CHECK (sku ~ '^[A-Z0-9][A-Z0-9._-]{1,63}$'),
    name              text NOT NULL CHECK (length(btrim(name)) BETWEEN 1 AND 200),
    description       text NOT NULL DEFAULT '' CHECK (length(description) <= 10000),
    category_id       uuid REFERENCES commerce.product_categories (id),
    product_type      text NOT NULL CHECK (product_type IN
                        ('software', 'saas', 'digital_license', 'it_service', 'ai_service', 'bundle')),
    status            text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'active', 'archived')),
    available         boolean NOT NULL DEFAULT true,
    product_version   text NOT NULL DEFAULT '' CHECK (length(product_version) <= 50),
    documentation_url text NOT NULL DEFAULT '' CHECK (length(documentation_url) <= 500),
    website_visible   boolean NOT NULL DEFAULT false,
    -- NULL means "use the default rate from the commercial settings".
    vat_rate          numeric(7,4) CHECK (vat_rate BETWEEN 0 AND 100),
    version           integer NOT NULL DEFAULT 1,
    created_at        timestamptz NOT NULL DEFAULT now(),
    updated_at        timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX products_category_idx ON commerce.products (category_id);
CREATE TRIGGER products_updated_at BEFORE UPDATE ON commerce.products
    FOR EACH ROW EXECUTE FUNCTION commerce.set_updated_at();

CREATE TABLE commerce.product_bundle_items (
    bundle_id  uuid NOT NULL REFERENCES commerce.products (id),
    product_id uuid NOT NULL REFERENCES commerce.products (id),
    quantity   integer NOT NULL CHECK (quantity BETWEEN 1 AND 10000),
    PRIMARY KEY (bundle_id, product_id),
    CHECK (bundle_id <> product_id)
);

-- File bytes live in the asset store; this table holds the reference and checksum.
CREATE TABLE commerce.product_assets (
    id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    product_id   uuid NOT NULL REFERENCES commerce.products (id),
    file_name    text NOT NULL CHECK (length(file_name) BETWEEN 1 AND 200),
    content_type text NOT NULL,
    size_bytes   integer NOT NULL CHECK (size_bytes > 0),
    sha256       text NOT NULL,
    uploaded_by  uuid NOT NULL REFERENCES commerce.users (id),
    created_at   timestamptz NOT NULL DEFAULT now(),
    archived_at  timestamptz
);
CREATE INDEX product_assets_product_idx ON commerce.product_assets (product_id);

CREATE TABLE commerce.customers (
    id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    kind         text NOT NULL CHECK (kind IN ('person', 'company')),
    name         text NOT NULL CHECK (length(btrim(name)) BETWEEN 1 AND 200),
    email        text NOT NULL DEFAULT '' CHECK (length(email) <= 320),
    phone        text NOT NULL DEFAULT '' CHECK (length(phone) <= 40),
    vat_number   text NOT NULL DEFAULT '' CHECK (length(vat_number) <= 32),
    -- Codice fiscale, encrypted by the application (AES-256-GCM).
    tax_code_enc bytea,
    notes        text NOT NULL DEFAULT '' CHECK (length(notes) <= 5000),
    external_ref text NOT NULL DEFAULT '' CHECK (length(external_ref) <= 100),
    status       text NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'archived', 'anonymised')),
    version      integer NOT NULL DEFAULT 1,
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX customers_name_idx ON commerce.customers (lower(name));
CREATE TRIGGER customers_updated_at BEFORE UPDATE ON commerce.customers
    FOR EACH ROW EXECUTE FUNCTION commerce.set_updated_at();

CREATE TABLE commerce.customer_addresses (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    customer_id uuid NOT NULL REFERENCES commerce.customers (id),
    kind        text NOT NULL CHECK (kind IN ('billing', 'shipping', 'registered')),
    line1       text NOT NULL CHECK (length(btrim(line1)) BETWEEN 1 AND 200),
    postal_code text NOT NULL CHECK (length(postal_code) <= 20),
    city        text NOT NULL CHECK (length(btrim(city)) BETWEEN 1 AND 100),
    province    text NOT NULL DEFAULT '' CHECK (length(province) <= 50),
    country     char(2) NOT NULL CHECK (country ~ '^[A-Z]{2}$')
);
CREATE INDEX customer_addresses_customer_idx ON commerce.customer_addresses (customer_id);

CREATE TABLE commerce.pricing_plans (
    id             uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    product_id     uuid NOT NULL REFERENCES commerce.products (id),
    name           text NOT NULL CHECK (length(btrim(name)) BETWEEN 1 AND 100),
    billing        text NOT NULL CHECK (billing IN ('one_time', 'month', 'year')),
    interval_count integer NOT NULL DEFAULT 1 CHECK (interval_count BETWEEN 1 AND 120),
    trial_days     integer NOT NULL DEFAULT 0 CHECK (trial_days BETWEEN 0 AND 365),
    -- Set for a plan negotiated with one customer.
    customer_id    uuid REFERENCES commerce.customers (id),
    active         boolean NOT NULL DEFAULT true,
    created_at     timestamptz NOT NULL DEFAULT now(),
    CHECK (billing <> 'one_time' OR (trial_days = 0 AND interval_count = 1))
);
CREATE INDEX pricing_plans_product_idx ON commerce.pricing_plans (product_id);

-- Price history: a new price closes the previous row. Amounts are never rewritten.
CREATE TABLE commerce.product_prices (
    id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    plan_id    uuid NOT NULL REFERENCES commerce.pricing_plans (id),
    currency   char(3) NOT NULL CHECK (currency IN ('EUR', 'USD', 'GBP', 'CHF')),
    amount     numeric(19,4) NOT NULL CHECK (amount >= 0),
    valid_from timestamptz NOT NULL DEFAULT now(),
    valid_to   timestamptz,
    created_by uuid NOT NULL REFERENCES commerce.users (id)
);
CREATE UNIQUE INDEX product_prices_current_key
    ON commerce.product_prices (plan_id, currency) WHERE valid_to IS NULL;

CREATE TABLE commerce.discounts (
    id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    name       text NOT NULL CHECK (length(btrim(name)) BETWEEN 1 AND 100),
    kind       text NOT NULL CHECK (kind IN ('percent', 'fixed')),
    value      numeric(19,4) NOT NULL CHECK (value > 0),
    currency   char(3) CHECK (currency IN ('EUR', 'USD', 'GBP', 'CHF')),
    starts_at  timestamptz,
    ends_at    timestamptz,
    active     boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    CHECK ((kind = 'percent' AND value <= 100 AND currency IS NULL)
        OR (kind = 'fixed' AND currency IS NOT NULL))
);

CREATE TABLE commerce.coupons (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    code            text NOT NULL UNIQUE CHECK (code ~ '^[A-Z0-9_-]{3,40}$'),
    discount_id     uuid NOT NULL REFERENCES commerce.discounts (id),
    max_redemptions integer CHECK (max_redemptions > 0),
    redemptions     integer NOT NULL DEFAULT 0 CHECK (redemptions >= 0),
    active          boolean NOT NULL DEFAULT true,
    created_at      timestamptz NOT NULL DEFAULT now(),
    CHECK (max_redemptions IS NULL OR redemptions <= max_redemptions)
);

CREATE SEQUENCE commerce.order_number_seq;

CREATE TABLE commerce.orders (
    id             uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    number         text NOT NULL UNIQUE,
    customer_id    uuid NOT NULL REFERENCES commerce.customers (id),
    -- Billing data as it was when the order was placed (accounting record).
    billing_name   text NOT NULL,
    billing_vat    text NOT NULL,
    currency       char(3) NOT NULL CHECK (currency IN ('EUR', 'USD', 'GBP', 'CHF')),
    status         text NOT NULL DEFAULT 'pending'
                     CHECK (status IN ('pending', 'confirmed', 'fulfilled', 'cancelled')),
    payment_method text NOT NULL CHECK (payment_method IN ('bank_transfer', 'card', 'cash', 'other')),
    coupon_id      uuid REFERENCES commerce.coupons (id),
    discount_id    uuid REFERENCES commerce.discounts (id),
    subtotal       numeric(19,4) NOT NULL CHECK (subtotal >= 0),
    discount_total numeric(19,4) NOT NULL CHECK (discount_total >= 0),
    tax_total      numeric(19,4) NOT NULL CHECK (tax_total >= 0),
    total          numeric(19,4) NOT NULL CHECK (total >= 0),
    notes          text NOT NULL DEFAULT '' CHECK (length(notes) <= 2000),
    created_by     uuid NOT NULL REFERENCES commerce.users (id),
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now(),
    CHECK (total = subtotal - discount_total + tax_total)
);
CREATE INDEX orders_customer_idx ON commerce.orders (customer_id);
CREATE INDEX orders_created_idx ON commerce.orders (created_at DESC);
CREATE TRIGGER orders_updated_at BEFORE UPDATE ON commerce.orders
    FOR EACH ROW EXECUTE FUNCTION commerce.set_updated_at();

CREATE TABLE commerce.order_items (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    order_id    uuid NOT NULL REFERENCES commerce.orders (id),
    line_no     integer NOT NULL,
    product_id  uuid NOT NULL REFERENCES commerce.products (id),
    plan_id     uuid NOT NULL REFERENCES commerce.pricing_plans (id),
    description text NOT NULL,
    quantity    integer NOT NULL CHECK (quantity BETWEEN 1 AND 100000),
    unit_price  numeric(19,4) NOT NULL CHECK (unit_price >= 0),
    discount    numeric(19,4) NOT NULL CHECK (discount >= 0),
    vat_rate    numeric(7,4) NOT NULL CHECK (vat_rate BETWEEN 0 AND 100),
    tax         numeric(19,4) NOT NULL CHECK (tax >= 0),
    total       numeric(19,4) NOT NULL CHECK (total >= 0),
    UNIQUE (order_id, line_no)
);
CREATE INDEX order_items_product_idx ON commerce.order_items (product_id);

CREATE TABLE commerce.order_status_history (
    id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    order_id    uuid NOT NULL REFERENCES commerce.orders (id),
    status      text NOT NULL,
    note        text NOT NULL DEFAULT '' CHECK (length(note) <= 500),
    changed_by  uuid NOT NULL REFERENCES commerce.users (id),
    changed_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX order_status_history_order_idx ON commerce.order_status_history (order_id);

CREATE TABLE commerce.idempotency_keys (
    user_id      uuid NOT NULL REFERENCES commerce.users (id),
    key          text NOT NULL CHECK (length(key) BETWEEN 8 AND 100),
    request_hash text NOT NULL,
    order_id     uuid REFERENCES commerce.orders (id),
    created_at   timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, key)
);

-- Least privilege: no DELETE except where a row is a mere association.
GRANT SELECT, INSERT, UPDATE ON
    commerce.product_categories, commerce.products, commerce.product_assets,
    commerce.customers, commerce.pricing_plans, commerce.discounts, commerce.coupons,
    commerce.idempotency_keys
    TO commerce_app;
GRANT SELECT, INSERT, DELETE ON commerce.product_bundle_items TO commerce_app;
GRANT SELECT, INSERT, DELETE ON commerce.customer_addresses TO commerce_app;
GRANT SELECT, INSERT ON commerce.product_prices TO commerce_app;
GRANT UPDATE (valid_to) ON commerce.product_prices TO commerce_app;
GRANT SELECT, INSERT ON commerce.orders TO commerce_app;
GRANT UPDATE (status, updated_at) ON commerce.orders TO commerce_app;
GRANT SELECT, INSERT ON commerce.order_items, commerce.order_status_history TO commerce_app;
GRANT USAGE ON SEQUENCE commerce.order_number_seq TO commerce_app;
