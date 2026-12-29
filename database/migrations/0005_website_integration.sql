-- Phase 5: website customers, hosted checkout and signed webhooks to the website.

-- The identity a customer signs in with on the website. No automatic linking by email.
ALTER TABLE commerce.customers
    ADD COLUMN identity_issuer  text CHECK (length(identity_issuer) <= 500),
    ADD COLUMN identity_subject text CHECK (length(identity_subject) BETWEEN 1 AND 255),
    ADD CHECK ((identity_issuer IS NULL) = (identity_subject IS NULL));
CREATE UNIQUE INDEX customers_identity_idx ON commerce.customers (identity_issuer, identity_subject);

-- Idempotency of orders placed on the website, scoped to the customer.
ALTER TABLE commerce.orders
    ADD COLUMN web_key  text,
    ADD COLUMN web_hash text;
CREATE UNIQUE INDEX orders_web_key_idx ON commerce.orders (customer_id, web_key);
GRANT UPDATE (web_key, web_hash) ON commerce.orders TO commerce_app;

-- The provider's payment page behind a pending payment.
CREATE TABLE commerce.checkout_sessions (
    payment_id uuid PRIMARY KEY REFERENCES commerce.payments (id),
    url        text NOT NULL,
    expires_at timestamptz NOT NULL
);
CREATE UNIQUE INDEX payments_provider_reference_idx
    ON commerce.payments (provider, provider_reference) WHERE provider <> 'manual';

CREATE TABLE commerce.webhook_endpoints (
    id         uuid PRIMARY KEY,
    url        text NOT NULL CHECK (length(url) <= 500),
    -- Signing secret, encrypted by the application.
    secret_enc bytea NOT NULL,
    active     boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE commerce.webhook_deliveries (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    endpoint_id     uuid NOT NULL REFERENCES commerce.webhook_endpoints (id),
    event_type      text NOT NULL,
    -- Identifiers only, never personal data.
    payload         jsonb NOT NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    attempts        integer NOT NULL DEFAULT 0,
    next_attempt_at timestamptz DEFAULT now(),
    delivered_at    timestamptz,
    last_error      text NOT NULL DEFAULT ''
);
CREATE INDEX webhook_deliveries_due_idx ON commerce.webhook_deliveries (next_attempt_at)
    WHERE delivered_at IS NULL;

GRANT SELECT, INSERT ON commerce.checkout_sessions, commerce.webhook_endpoints,
    commerce.webhook_deliveries TO commerce_app;
GRANT UPDATE (active) ON commerce.webhook_endpoints TO commerce_app;
GRANT UPDATE (attempts, next_attempt_at, delivered_at, last_error)
    ON commerce.webhook_deliveries TO commerce_app;

-- Events are queued by the database, in the same transaction as the change they report.
CREATE FUNCTION commerce.enqueue_event(event text, data jsonb) RETURNS void LANGUAGE sql AS $$
    INSERT INTO commerce.webhook_deliveries (endpoint_id, event_type, payload)
    SELECT id, event, data FROM commerce.webhook_endpoints WHERE active
$$;

CREATE FUNCTION commerce.order_events() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.provisioned_at IS NULL AND NEW.provisioned_at IS NOT NULL THEN
        PERFORM commerce.enqueue_event('order.paid',
            jsonb_build_object('order_id', NEW.id, 'customer_id', NEW.customer_id));
    END IF;
    IF OLD.status <> 'cancelled' AND NEW.status = 'cancelled' THEN
        PERFORM commerce.enqueue_event('order.cancelled',
            jsonb_build_object('order_id', NEW.id, 'customer_id', NEW.customer_id));
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER orders_events AFTER UPDATE ON commerce.orders
    FOR EACH ROW EXECUTE FUNCTION commerce.order_events();

CREATE FUNCTION commerce.payment_events() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_TABLE_NAME = 'refunds' THEN
        PERFORM commerce.enqueue_event('payment.refunded',
            (SELECT jsonb_build_object('payment_id', p.id, 'order_id', p.order_id)
               FROM commerce.payments p WHERE p.id = NEW.payment_id));
    ELSIF NEW.status = 'failed' AND (TG_OP = 'INSERT' OR OLD.status <> 'failed') THEN
        PERFORM commerce.enqueue_event('payment.failed',
            jsonb_build_object('payment_id', NEW.id, 'order_id', NEW.order_id));
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER payments_events AFTER INSERT OR UPDATE ON commerce.payments
    FOR EACH ROW EXECUTE FUNCTION commerce.payment_events();
CREATE TRIGGER refunds_events AFTER INSERT ON commerce.refunds
    FOR EACH ROW EXECUTE FUNCTION commerce.payment_events();

CREATE FUNCTION commerce.subscription_webhooks() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM commerce.enqueue_event('subscription.' || NEW.event,
        (SELECT jsonb_build_object('subscription_id', s.id, 'customer_id', s.customer_id)
           FROM commerce.subscriptions s WHERE s.id = NEW.subscription_id));
    RETURN NEW;
END $$;
CREATE TRIGGER subscription_events_webhooks AFTER INSERT ON commerce.subscription_events
    FOR EACH ROW EXECUTE FUNCTION commerce.subscription_webhooks();

CREATE FUNCTION commerce.license_webhooks() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE event text;
BEGIN
    IF TG_OP = 'INSERT' THEN event := 'license.issued';
    ELSIF OLD.status <> NEW.status THEN event := 'license.' || NEW.status;
    ELSE RETURN NEW;
    END IF;
    PERFORM commerce.enqueue_event(event,
        jsonb_build_object('license_id', NEW.id, 'customer_id', NEW.customer_id));
    RETURN NEW;
END $$;
CREATE TRIGGER licenses_webhooks AFTER INSERT OR UPDATE ON commerce.licenses
    FOR EACH ROW EXECUTE FUNCTION commerce.license_webhooks();
