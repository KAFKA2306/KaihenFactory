with extracted as (
    select * from read_ndjson('{{ env_var("KAIHEN_DATA_ROOT") | replace("'", "''") }}/sources/events.ndjson', columns = {event_id: 'varchar', event_type: 'varchar', attempt_id: 'varchar', selection_id: 'varchar', stage: 'varchar', symptom: 'varchar', occurred_at: 'varchar', request_hash: 'varchar', output_prefab_guid: 'varchar', prefab_sha256: 'varchar', upload_setting_id: 'varchar', platform: 'varchar', upload_result: 'varchar', blueprint_id: 'varchar', source: 'varchar', occurred_at_epoch_ms: 'bigint', error_code: 'varchar', missing_guids: 'varchar[]', script_guids: 'varchar[]', target_guid: 'varchar', issue_id: 'varchar', occurrence_event_id: 'varchar', cause: 'varchar', resolution: 'varchar', evidence: 'varchar', resolution_result: 'varchar', resume_condition: 'varchar', condition_hash: 'varchar', referenced_by: 'struct(guid varchar, referrers varchar[])[]', missing_prerequisites: 'struct(kind varchar, target varchar, summary varchar, referrers varchar[])[]', dependency_hashes: 'struct(expected varchar, actual varchar)[]'})
), deduplicated as (
    select distinct * from extracted
), unique_event_ids as (
    select trim(event_id) as event_id
    from deduplicated
    where nullif(trim(coalesce(event_id, '')), '') is not null
    group by trim(event_id)
    having count(*) = 1
)
select e.* exclude (dependency_hashes),
    case when e.event_type = 'upload' and e.upload_result = 'success' then
        case when e.dependency_hashes is null or len(e.dependency_hashes) = 0 then 'unknown'
             when exists (select 1 from unnest(e.dependency_hashes) as d(pair)
                          where pair.expected is distinct from pair.actual) then 'changed'
             else 'match' end
    end as dependency_state
from deduplicated e
where nullif(trim(coalesce(e.event_id, '')), '') is null
   or trim(e.event_id) in (select event_id from unique_event_ids)
