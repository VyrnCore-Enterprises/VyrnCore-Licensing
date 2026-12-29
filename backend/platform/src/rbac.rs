//! Roles and permissions are read from the Commerce database, never from token claims.
use sqlx::PgConnection;
use std::collections::BTreeSet;
use uuid::Uuid;

macro_rules! permissions {
    ($($variant:ident => $key:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Permission { $($variant),+ }

        impl Permission {
            pub const ALL: &'static [Permission] = &[$(Permission::$variant),+];

            pub fn key(self) -> &'static str {
                match self { $(Permission::$variant => $key),+ }
            }
        }
    };
}

permissions! {
    CatalogRead => "catalog.read", CatalogWrite => "catalog.write",
    PricingRead => "pricing.read", PricingWrite => "pricing.write",
    CustomersRead => "customers.read", CustomersWrite => "customers.write",
    OrdersRead => "orders.read", OrdersWrite => "orders.write",
    PaymentsRead => "payments.read", PaymentsWrite => "payments.write",
    LicensesRead => "licenses.read", LicensesWrite => "licenses.write",
    SubscriptionsRead => "subscriptions.read", SubscriptionsWrite => "subscriptions.write",
    ContractsRead => "contracts.read", ContractsWrite => "contracts.write",
    ReportsRead => "reports.read",
    SettingsRead => "settings.read", SettingsWrite => "settings.write",
    UsersRead => "users.read", UsersManage => "users.manage",
    AuditRead => "audit.read",
}

pub const SUPER_ADMIN: &str = "super_admin";

#[derive(Clone, Debug)]
pub struct Principal {
    pub user_id: Uuid,
    pub display_name: String,
    pub email: String,
    pub roles: Vec<String>,
    pub permissions: BTreeSet<String>,
}

impl Principal {
    pub fn can(&self, permission: Permission) -> bool {
        self.permissions.contains(permission.key())
    }

    pub fn is_super_admin(&self) -> bool {
        self.roles.iter().any(|r| r == SUPER_ADMIN)
    }
}

/// Returns `None` for unknown identities and disabled users.
pub async fn load_principal(
    conn: &mut PgConnection,
    issuer: &str,
    subject: &str,
) -> Result<Option<Principal>, sqlx::Error> {
    let user: Option<(Uuid, String, String)> = sqlx::query_as(
        "SELECT u.id, u.display_name, u.email
           FROM commerce.external_identity_references i
           JOIN commerce.users u ON u.id = i.user_id
          WHERE i.issuer = $1 AND i.subject = $2 AND u.status = 'active'",
    )
    .bind(issuer)
    .bind(subject)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((user_id, display_name, email)) = user else {
        return Ok(None);
    };

    let roles: Vec<String> = sqlx::query_scalar(
        "SELECT role_key FROM commerce.user_roles WHERE user_id = $1 ORDER BY role_key",
    )
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await?;
    let permissions: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT p.permission_key
           FROM commerce.user_roles r
           JOIN commerce.role_permissions p ON p.role_key = r.role_key
          WHERE r.user_id = $1",
    )
    .bind(user_id)
    .fetch_all(conn)
    .await?;

    Ok(Some(Principal {
        user_id,
        display_name,
        email,
        roles,
        permissions: permissions.into_iter().collect(),
    }))
}
