with extracted as (
    select * from read_ndjson('{{ env_var("KAIHEN_DATA_ROOT") | replace("'", "''") }}/sources/events.ndjson', columns = {event_id: 'varchar', event_type: 'varchar', attempt_id: 'varchar', selection_id: 'varchar', stage: 'varchar', symptom: 'varchar', occurred_at: 'varchar', request_hash: 'varchar', output_prefab_guid: 'varchar', prefab_sha256: 'varchar', upload_setting_id: 'varchar', platform: 'varchar', upload_result: 'varchar', blueprint_id: 'varchar', source: 'varchar', occurred_at_epoch_ms: 'bigint', error_code: 'varchar', missing_guids: 'varchar[]', script_guids: 'varchar[]', target_guid: 'varchar', issue_id: 'varchar', occurrence_event_id: 'varchar', cause: 'varchar', resolution: 'varchar', evidence: 'varchar', resolution_result: 'varchar', resume_condition: 'varchar', condition_hash: 'varchar', referenced_by: 'struct(guid varchar, referrers varchar[])[]', missing_prerequisites: 'struct(kind varchar, target varchar, summary varchar, referrers varchar[])[]', dependency_hashes: 'struct(expected varchar, actual varchar)[]'})
)
select * exclude (dependency_hashes),
    case when event_type = 'upload' and upload_result = 'success' then
        case when dependency_hashes is null or len(dependency_hashes) = 0 then 'unknown'
             when exists (select 1 from unnest(dependency_hashes) as d(pair)
                          where pair.expected is distinct from pair.actual) then 'changed'
             else 'match' end
    end as dependency_state
from extracted
