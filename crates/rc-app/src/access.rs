//! Who is acting and what they may do.

use rc_db::Time;
use std::net::IpAddr;
use uuid::Uuid;

macro_rules! permissions {
    ($( $(#[$strong:ident])? $name:ident = $key:literal, )*) => {
        /// A right to do one kind of thing. Roles store the keys.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Permission {
            /// No identity needed: signing in, accepting an invitation.
            Anyone,
            /// Any signed-in staff member, about themselves only.
            Myself,
            /// Never granted to people: the worker and the command line.
            System,
            $($name,)*
        }
        impl Permission {
            /// Everything a role can contain.
            pub const ALL: &[Permission] = &[$(Permission::$name,)*];
            pub fn key(self) -> &'static str {
                match self {
                    Permission::Anyone => "anyone",
                    Permission::Myself => "myself",
                    Permission::System => "system",
                    $(Permission::$name => $key,)*
                }
            }
            /// Strong rights lead to money, secrets or code. They require a second factor by default.
            pub fn strong(self) -> bool {
                match self {
                    $(Permission::$name => permissions!(@ $($strong)?),)*
                    _ => false,
                }
            }
        }
    };
    (@ strong) => { true };
    (@) => { false };
}
permissions! {
    StaffRead = "staff.read",
    #[strong] StaffWrite = "staff.write",
    StoreRead = "store.read",
    StoreWrite = "store.write",
    CatalogRead = "catalog.read",
    CatalogWrite = "catalog.write",
    PriceWrite = "price.write",
    StockRead = "stock.read",
    StockWrite = "stock.write",
    PromotionRead = "promotion.read",
    PromotionWrite = "promotion.write",
    OrderRead = "order.read",
    OrderWrite = "order.write",
    PaymentWrite = "payment.write",
    // Whoever writes the bank account gets the money.
    #[strong] CheckoutWrite = "checkout.write",
    ContentRead = "content.read",
    ContentWrite = "content.write",
    #[strong] ThemeWrite = "theme.write",
    TaxWrite = "tax.write",
    SettingRead = "setting.read",
    SettingWrite = "setting.write",
    #[strong] SecretWrite = "secret.write",
    #[strong] ApiClientWrite = "api_client.write",
    AuditRead = "audit.read",
    MediaRead = "media.read",
    MediaWrite = "media.write",
    ModuleRead = "module.read",
    #[strong] ModuleManage = "module.manage",
    SystemRead = "system.read",
    #[strong] SystemManage = "system.manage",
}

/// Grants every permission, including those added by future versions and modules.
pub const EVERYTHING: &str = "*";

/// What part of the business a command touches. A grant may cover all of it, one store or one vendor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    All,
    Store(Uuid),
    Vendor(Uuid),
    /// Any grant is enough, because the query itself filters rows by [`Actor::visible_stores`].
    Filtered,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Grant {
    pub permissions: Vec<String>,
    pub store: Option<Uuid>,
    pub vendor: Option<Uuid>,
}
impl Grant {
    fn has(&self, key: &str) -> bool {
        self.permissions.iter().any(|p| p == key || p == EVERYTHING)
    }
    fn covers(&self, scope: Scope) -> bool {
        match (self.store, self.vendor, scope) {
            (None, None, _) | (_, _, Scope::Filtered) => true,
            (Some(s), None, Scope::Store(x)) => s == x,
            (None, Some(v), Scope::Vendor(x)) => v == x,
            _ => false,
        }
    }
}

/// Nobody can hand out more than they have. `EVERYTHING` is handed out only by those who have it.
pub(crate) fn may_delegate(has: &[Grant], permissions: &[String], store: Option<Uuid>, vendor: Option<Uuid>) -> bool {
    let scope = match (store, vendor) {
        (None, None) => Scope::All,
        (None, Some(v)) => Scope::Vendor(v),
        // A store of one vendor is narrower than either, so either would do; ask for the store.
        (Some(s), _) => Scope::Store(s),
    };
    permissions.iter().all(|p| has.iter().any(|g| g.has(p) && g.covers(scope)))
}

#[derive(Clone, Debug)]
pub enum Actor {
    Anonymous,
    /// The worker, the scheduler, the command line.
    System,
    Staff {
        id: Uuid,
        session: [u8; 32],
        grants: Vec<Grant>,
        mfa: Mfa,
        confirmed_at: Time,
    },
    Api {
        id: Uuid,
        grant: Grant,
    },
    Module {
        id: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mfa {
    /// The account has no second factor.
    Off,
    /// The password was right, the code has not been entered yet. Nothing but entering it is allowed.
    Pending,
    Passed,
}

impl Actor {
    fn grants(&self) -> &[Grant] {
        match self {
            Actor::Staff { mfa: Mfa::Pending, .. } => &[],
            Actor::Staff { grants, .. } => grants,
            Actor::Api { grant, .. } => std::slice::from_ref(grant),
            _ => &[],
        }
    }

    /// Checks the grants only. Second factor and password confirmation are the executor's job.
    pub fn may(&self, permission: Permission, scope: Scope) -> bool {
        match (permission, self) {
            (_, Actor::System) | (Permission::Anyone, _) => true,
            (Permission::System, _) => false,
            (Permission::Myself, Actor::Staff { mfa, .. }) => *mfa != Mfa::Pending,
            (Permission::Myself, _) => false,
            _ => self.may_key(permission.key(), scope),
        }
    }
    /// The same for permissions declared by modules, which are known only at run time.
    pub fn may_key(&self, key: &str, scope: Scope) -> bool {
        matches!(self, Actor::System) || self.grants().iter().any(|g| g.has(key) && g.covers(scope))
    }

    pub fn may_delegate(&self, permissions: &[String], store: Option<Uuid>, vendor: Option<Uuid>) -> bool {
        matches!(self, Actor::System) || may_delegate(self.grants(), permissions, store, vendor)
    }

    /// `None` means all stores.
    pub fn visible_stores(&self, permission: Permission) -> Option<Vec<Uuid>> {
        if self.may_key(permission.key(), Scope::All) {
            return None;
        }
        Some(self.grants().iter().filter(|g| g.has(permission.key()) && g.vendor.is_none()).filter_map(|g| g.store).collect())
    }

    pub fn staff_id(&self) -> Option<Uuid> {
        match self {
            Actor::Staff { id, .. } => Some(*id),
            _ => None,
        }
    }
    pub(crate) fn audit(&self) -> (&'static str, Option<String>) {
        match self {
            Actor::Anonymous | Actor::System => ("system", None),
            Actor::Staff { id, .. } => ("staff", Some(id.to_string())),
            Actor::Api { id, .. } => ("api", Some(id.to_string())),
            Actor::Module { id } => ("module", Some(id.clone())),
        }
    }
}

/// The actor together with where the request came from.
#[derive(Clone, Debug)]
pub struct Who {
    pub actor: Actor,
    pub request_id: String,
    pub ip: Option<IpAddr>,
}
impl Who {
    pub fn system() -> Self {
        Who { actor: Actor::System, request_id: Uuid::now_v7().to_string(), ip: None }
    }
    pub fn module(id: &str, request_id: &str) -> Self {
        Who { actor: Actor::Module { id: id.into() }, request_id: request_id.into(), ip: None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn staff(grants: Vec<Grant>, mfa: Mfa) -> Actor {
        Actor::Staff { id: Uuid::nil(), session: [0; 32], grants, mfa, confirmed_at: Time::now() }
    }
    fn grant(p: &[&str], store: Option<Uuid>, vendor: Option<Uuid>) -> Grant {
        Grant { permissions: p.iter().map(|s| s.to_string()).collect(), store, vendor }
    }

    #[test]
    fn grants_cover_only_their_scope() {
        let (s1, s2, v1) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let a = staff(vec![grant(&["store.write"], Some(s1), None), grant(&["media.read"], None, Some(v1))], Mfa::Off);
        let w = Permission::StoreWrite;
        assert!(a.may(w, Scope::Store(s1)) && !a.may(w, Scope::Store(s2)) && !a.may(w, Scope::All) && !a.may(w, Scope::Vendor(v1)));
        assert!(a.may(Permission::MediaRead, Scope::Vendor(v1)) && !a.may(Permission::MediaRead, Scope::Store(s1)));
        assert_eq!(a.visible_stores(w), Some(vec![s1]));
        assert_eq!(a.visible_stores(Permission::MediaRead), Some(vec![]), "a vendor grant opens no store");
        assert!(!a.may(Permission::System, Scope::All));
    }

    #[test]
    fn unfinished_second_factor_allows_nothing() {
        let a = staff(vec![grant(&["*"], None, None)], Mfa::Pending);
        assert!(Permission::ALL.iter().all(|p| !a.may(*p, Scope::All) && !a.may(*p, Scope::Filtered)));
        assert!(!a.may(Permission::Myself, Scope::All));
    }

    #[test]
    fn nobody_delegates_more_than_they_have() {
        let s1 = Uuid::from_u128(1);
        let manager = staff(vec![grant(&["staff.write", "media.read"], None, None), grant(&["store.write"], Some(s1), None)], Mfa::Off);
        let p = |x: &[&str]| x.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(manager.may_delegate(&p(&["media.read"]), None, None));
        assert!(manager.may_delegate(&p(&["store.write"]), Some(s1), None));
        assert!(!manager.may_delegate(&p(&["store.write"]), None, None));
        assert!(!manager.may_delegate(&p(&["*"]), None, None));
        assert!(!manager.may_delegate(&p(&["module.manage"]), Some(s1), None));
        assert!(staff(vec![grant(&["*"], None, None)], Mfa::Off).may_delegate(&p(&["*", "module:acme.x:labels"]), None, None));
    }
}
