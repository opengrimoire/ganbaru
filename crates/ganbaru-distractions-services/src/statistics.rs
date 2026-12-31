//! The statistics read of the active vault, under its current rules and this device's zone.

use ganbaru_distractions::statistics::{
    self, DistractionsStatistics, SourceRules, StatisticsRange, StatisticsRequest, StatisticsScope,
};
use ganbaru_vault::access::VaultAccess;

use crate::rule_store;

/// Reads the statistics of `scope` over `range`, ending today. A `target` narrows them to one rule
/// of the block list of the scope. It neither flushes this device's totals nor writes anything
/// else to the vault.
pub async fn load(
    vault: &VaultAccess,
    scope: StatisticsScope,
    range: StatisticsRange,
    target: Option<&str>,
) -> Result<DistractionsStatistics, String> {
    let snapshot = rule_store::snapshot(vault).await?;
    let vault_id = snapshot.vault_id;
    let root = snapshot.root;
    // The first read of the installed apps scans the disk.
    let rules = vault
        .runtime()
        .spawn_blocking(move || {
            #[cfg_attr(not(desktop), allow(unused_mut))]
            let mut rules = SourceRules::from_root(&root)?;
            #[cfg(desktop)]
            if scope.includes_desktop_apps() {
                rules.add_installed_apps(crate::catalog::desktop_catalog_index().apps());
            }
            Ok::<_, String>(rules)
        })
        .await
        .map_err(|error| format!("distraction statistics rules worker: {error}"))??;
    let zone = ganbaru_civil_time::system_zone()?;
    let now_ms = ganbaru_vault::now_utc().timestamp_millis();
    let today = ganbaru_civil_time::instant_to_local(now_ms, &zone)?.date();
    let device_id = vault.device_id()?;
    let active = vault.connect_active().await?;
    if active.vault_id != vault_id {
        return Err("vault changed while reading distraction statistics".into());
    }
    let mut transaction = active
        .pool
        .begin()
        .await
        .map_err(|error| format!("begin distraction statistics read: {error}"))?;
    let request = StatisticsRequest {
        scope,
        range,
        target,
        today,
        zone: &zone,
        device_id: &device_id,
    };
    let statistics = statistics::load(&mut transaction, &rules, &request).await?;
    transaction
        .commit()
        .await
        .map_err(|error| format!("finish distraction statistics read: {error}"))?;
    Ok(statistics)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ganbaru_distractions::config::store::{HostList, RuleEdit, apply};
    use ganbaru_vault::db::DatabaseState;
    use ganbaru_vault::test_support::{TestDirectory, activate_test_vault};
    use ganbaru_vault::write_fence::VaultWriteFence;
    use tokio::runtime::Handle;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_active_vault_is_read_under_its_rules_without_flushing_totals() {
        let device = TestDirectory::new("distraction-statistics");
        activate_test_vault(
            device.path(),
            &device.path().join("vault"),
            "statistics-vault",
            "own",
        )
        .expect("activate the test vault");
        let vault = VaultAccess::new(
            device.path(),
            DatabaseState::default(),
            VaultWriteFence::default(),
            Handle::current(),
        );
        let pool = vault.connect().await.expect("open the test vault");
        let now_ms = ganbaru_vault::now_utc().timestamp_millis();
        apply(
            &pool,
            &RuleEdit::AddHosts {
                list: HostList::Blocked,
                hosts: vec!["listed.example".into()],
            },
            now_ms,
        )
        .await
        .expect("block a host");
        let zone = ganbaru_civil_time::system_zone().expect("system zone");
        let today = ganbaru_civil_time::local_date_key(now_ms, &zone).expect("today");
        for host in ["listed.example", "private.example"] {
            sqlx::query(
                "INSERT INTO distractions_usage_samples
                     (id, source_type, source_key, started_at_ms, elapsed_seconds, local_date,
                      created_at_ms)
                 VALUES (?1, 'website', ?1, ?2, 60, ?3, ?2)",
            )
            .bind(host)
            .bind(now_ms)
            .bind(&today)
            .execute(&pool)
            .await
            .expect("store a sample");
        }

        for target in [None, Some("listed.example")] {
            let statistics = load(
                &vault,
                StatisticsScope::Websites,
                StatisticsRange::Week,
                target,
            )
            .await
            .expect("read statistics");
            let keys: Vec<_> = statistics
                .sources
                .iter()
                .map(|source| source.source_key.as_str())
                .collect();
            assert_eq!(keys, ["listed.example"]);
            assert_eq!(statistics.devices.len(), 1);
            assert!(statistics.devices[0].this_device);
        }
        let unlisted = load(
            &vault,
            StatisticsScope::Websites,
            StatisticsRange::Week,
            Some("private.example"),
        )
        .await
        .expect("read the statistics of an unlisted host");
        assert!(unlisted.sources.is_empty() && unlisted.devices.is_empty());
        let totals: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM distractions_usage_totals")
            .fetch_one(&pool)
            .await
            .expect("count totals");
        assert_eq!(totals, 0);
    }
}
