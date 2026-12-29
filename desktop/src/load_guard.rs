use anyhow::{Result, bail};
use gpui_shell::policy::{self, Policy};
use std::cell::Cell;

thread_local! { static LOADING: Cell<bool> = const { Cell::new(false) }; }

pub(crate) struct LoadGuard;

impl LoadGuard {
    pub(crate) fn enter(bound: Policy) -> Result<Self> {
        if LOADING.with(|loading| loading.replace(true)) {
            bail!("Nested package load is not allowed");
        }
        policy::set_default(bound);
        Ok(Self)
    }
}

impl Drop for LoadGuard {
    fn drop(&mut self) {
        policy::set_default(Policy::new());
        LOADING.with(|loading| loading.set(false));
    }
}

#[cfg(test)]
mod tests {
    use super::LoadGuard;
    use gpui_shell::{
        Capabilities,
        policy::{self, Policy},
    };

    #[test]
    fn content_load_scope_restores_deny_after_normal_error_and_unwind() {
        let bound = || {
            Policy::new()
                .with_application("first")
                .with_capabilities(Capabilities::new().network_hosts(["example.test".to_owned()]))
        };
        let guard = LoadGuard::enter(bound()).unwrap();
        assert!(policy::default().capabilities().may_reach("example.test"));
        assert!(LoadGuard::enter(Policy::new().with_application("second")).is_err());
        drop(guard);
        assert!(!policy::default().capabilities().may_reach("example.test"));
        let fail = || -> anyhow::Result<()> {
            let _guard = LoadGuard::enter(bound())?;
            anyhow::bail!("load failed")
        };
        assert!(fail().is_err());
        assert!(!policy::default().capabilities().may_reach("example.test"));
        let _ = std::panic::catch_unwind(|| {
            let _guard = LoadGuard::enter(bound()).unwrap();
            panic!("load failed");
        });
        assert!(!policy::default().capabilities().may_reach("example.test"));
        assert!(LoadGuard::enter(Policy::new()).is_ok());
    }
}
