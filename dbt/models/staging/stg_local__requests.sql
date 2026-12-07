with requests as (
    select * from read_ndjson('{{ env_var("KAIHEN_DATA_ROOT") | replace("'", "''") }}/sources/requests.ndjson', columns = {selection_id: 'varchar', origin: 'varchar', decision: 'varchar', request_hash: 'varchar', saved_at_ns: 'bigint', avatar_name: 'varchar', compatibility_confirmed: 'boolean', compatibility_source: 'varchar', platforms: 'varchar[]', supersedes_selection_id: 'varchar', update_from_selection_id: 'varchar', upload_mode: 'varchar', visibility: 'varchar', public_confirmed: 'boolean', fit_mode: 'varchar', source_character: 'varchar', target_character: 'varchar', profile_id: 'varchar', remove_objects: 'varchar[]', floor_adjust_offset: 'double', overrides: 'struct(kind varchar, target_path varchar, name varchar, value double, enabled boolean, rgba double[])[]', avatar_product_key: 'varchar', avatar_prefab_guid: 'varchar', avatar_package: 'struct(source varchar, sha256 varchar)', items: 'struct(product_key varchar, prefab_guid varchar, fit_mode varchar, source_character varchar, target_character varchar, profile_id varchar, remove_objects varchar[], attach_target varchar, package struct(source varchar, sha256 varchar))[]', proposal_key: 'varchar', proposal_score: 'double', proposal_budget_jpy: 'bigint', extra_cost_jpy: 'bigint', conversion_required: 'boolean', actionable_now: 'boolean', external_product_id: 'varchar', external_booth_url: 'varchar', external_thumbnail_url: 'varchar', caveats: 'varchar[]', proposal_reason: 'varchar', condition_hash: 'varchar'})
)
select r.*, not exists (
    select 1 from requests successor
    where successor.decision in ('accepted', 'rejected', 'cancelled', 'dismissed')
      and successor.supersedes_selection_id = r.selection_id
) as is_current
from requests r
