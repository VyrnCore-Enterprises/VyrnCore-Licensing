-- A delayed payment method completes the provider's page before the money arrives: the
-- page is marked as never expiring, so that no second payment is opened meanwhile.
GRANT UPDATE (expires_at) ON commerce.checkout_sessions TO commerce_app;
