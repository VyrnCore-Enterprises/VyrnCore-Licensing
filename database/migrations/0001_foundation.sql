-- Phase 1: identity references, RBAC, audit log, commercial settings.
-- Runs as commerce_owner. The runtime role commerce_app must already exist.

CREATE SCHEMA commerce;

CREATE FUNCTION commerce.set_updated_at() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.updated_at := now();
    RETURN NEW;
END $$;

CREATE TABLE commerce.users (
    id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    display_name text NOT NULL CHECK (length(btrim(display_name)) BETWEEN 1 AND 200),
    email        text NOT NULL CHECK (length(email) <= 320 AND position('@' IN email) > 1),
    status       text NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'disabled')),
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX users_email_key ON commerce.users (lower(email));
CREATE TRIGGER users_updated_at BEFORE UPDATE ON commerce.users
    FOR EACH ROW EXECUTE FUNCTION commerce.set_updated_at();

CREATE TABLE commerce.external_identity_references (
    id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id    uuid NOT NULL REFERENCES commerce.users (id),
    issuer     text NOT NULL CHECK (length(issuer) BETWEEN 1 AND 500),
    subject    text NOT NULL CHECK (length(subject) BETWEEN 1 AND 255),
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (issuer, subject)
);
CREATE INDEX external_identity_user_idx ON commerce.external_identity_references (user_id);

CREATE TABLE commerce.roles (
    key  text PRIMARY KEY,
    name text NOT NULL
);

CREATE TABLE commerce.permissions (
    key text PRIMARY KEY
);

CREATE TABLE commerce.role_permissions (
    role_key       text NOT NULL REFERENCES commerce.roles (key),
    permission_key text NOT NULL REFERENCES commerce.permissions (key),
    PRIMARY KEY (role_key, permission_key)
);

CREATE TABLE commerce.user_roles (
    user_id    uuid NOT NULL REFERENCES commerce.users (id),
    role_key   text NOT NULL REFERENCES commerce.roles (key),
    granted_by uuid REFERENCES commerce.users (id),
    granted_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, role_key)
);

CREATE TABLE commerce.audit_logs (
    id            bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    occurred_at   timestamptz NOT NULL DEFAULT now(),
    actor_user_id uuid REFERENCES commerce.users (id),
    action        text NOT NULL,
    entity_type   text NOT NULL,
    entity_id     text NOT NULL,
    request_id    text,
    before_data   jsonb,
    after_data    jsonb
);
CREATE INDEX audit_logs_entity_idx ON commerce.audit_logs (entity_type, entity_id);

CREATE FUNCTION commerce.reject_audit_change() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'audit_logs is append-only';
END $$;
CREATE TRIGGER audit_logs_no_change BEFORE UPDATE OR DELETE ON commerce.audit_logs
    FOR EACH ROW EXECUTE FUNCTION commerce.reject_audit_change();
CREATE TRIGGER audit_logs_no_truncate BEFORE TRUNCATE ON commerce.audit_logs
    FOR EACH STATEMENT EXECUTE FUNCTION commerce.reject_audit_change();

CREATE TABLE commerce.commercial_settings (
    id               boolean PRIMARY KEY DEFAULT true CHECK (id),
    legal_name       text NOT NULL DEFAULT '' CHECK (length(legal_name) <= 200),
    vat_number       text NOT NULL DEFAULT '' CHECK (length(vat_number) <= 32),
    default_currency char(3) NOT NULL DEFAULT 'EUR' CHECK (default_currency ~ '^[A-Z]{3}$'),
    default_vat_rate numeric(7,4) NOT NULL DEFAULT 22 CHECK (default_vat_rate BETWEEN 0 AND 100),
    version          integer NOT NULL DEFAULT 1,
    updated_at       timestamptz NOT NULL DEFAULT now(),
    updated_by       uuid REFERENCES commerce.users (id)
);
CREATE TRIGGER commercial_settings_updated_at BEFORE UPDATE ON commerce.commercial_settings
    FOR EACH ROW EXECUTE FUNCTION commerce.set_updated_at();
INSERT INTO commerce.commercial_settings DEFAULT VALUES;

-- Reference data (required in every environment).
INSERT INTO commerce.roles (key, name) VALUES
    ('super_admin', 'Super Administrator'),
    ('commerce_admin', 'Commerce Administrator'),
    ('sales_manager', 'Sales Manager'),
    ('finance_manager', 'Finance Manager'),
    ('product_manager', 'Product Manager'),
    ('read_only', 'Read Only');

INSERT INTO commerce.permissions (key) VALUES
    ('catalog.read'), ('catalog.write'),
    ('pricing.read'), ('pricing.write'),
    ('customers.read'), ('customers.write'),
    ('orders.read'), ('orders.write'),
    ('payments.read'), ('payments.write'),
    ('licenses.read'), ('licenses.write'),
    ('subscriptions.read'), ('subscriptions.write'),
    ('contracts.read'), ('contracts.write'),
    ('reports.read'),
    ('settings.read'), ('settings.write'),
    ('users.read'), ('users.manage'),
    ('audit.read');

INSERT INTO commerce.role_permissions (role_key, permission_key)
SELECT 'super_admin', key FROM commerce.permissions;

INSERT INTO commerce.role_permissions (role_key, permission_key)
SELECT 'commerce_admin', key FROM commerce.permissions WHERE key <> 'users.manage';

INSERT INTO commerce.role_permissions (role_key, permission_key)
SELECT 'read_only', key FROM commerce.permissions
WHERE key LIKE '%.read' AND key NOT IN ('audit.read', 'users.read');

INSERT INTO commerce.role_permissions (role_key, permission_key)
SELECT 'sales_manager', unnest(ARRAY[
    'catalog.read', 'pricing.read', 'customers.read', 'customers.write',
    'orders.read', 'orders.write', 'licenses.read', 'subscriptions.read',
    'subscriptions.write', 'contracts.read', 'contracts.write', 'reports.read',
    'settings.read']);

INSERT INTO commerce.role_permissions (role_key, permission_key)
SELECT 'finance_manager', unnest(ARRAY[
    'catalog.read', 'pricing.read', 'pricing.write', 'customers.read', 'orders.read',
    'payments.read', 'payments.write', 'subscriptions.read', 'contracts.read',
    'reports.read', 'settings.read', 'settings.write', 'audit.read']);

INSERT INTO commerce.role_permissions (role_key, permission_key)
SELECT 'product_manager', unnest(ARRAY[
    'catalog.read', 'catalog.write', 'pricing.read', 'pricing.write',
    'licenses.read', 'licenses.write', 'reports.read', 'settings.read']);

-- Least privilege for the runtime role.
GRANT USAGE ON SCHEMA commerce TO commerce_app;
GRANT SELECT ON commerce.roles, commerce.permissions, commerce.role_permissions TO commerce_app;
GRANT SELECT, INSERT, UPDATE ON commerce.users TO commerce_app;
GRANT SELECT, INSERT ON commerce.external_identity_references TO commerce_app;
GRANT SELECT, INSERT, DELETE ON commerce.user_roles TO commerce_app;
GRANT SELECT, INSERT ON commerce.audit_logs TO commerce_app;
GRANT SELECT, UPDATE ON commerce.commercial_settings TO commerce_app;
