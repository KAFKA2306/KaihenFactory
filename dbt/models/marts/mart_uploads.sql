with requests as (
    select r.*, unnest(platforms) as platform
    from {{ ref('stg_local__requests') }} r
), upload_evidence as (
    select *
    from {{ ref('stg_local__events') }}
    where event_type = 'upload' and source in ('manual_content_manager', 'cau_0_3_12') and upload_result = 'success'
      and regexp_full_match(blueprint_id, 'avtr_[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}')
), confirmed as (
    select selection_id, request_hash, output_prefab_guid, prefab_sha256, upload_setting_id, platform,
        case when count(distinct blueprint_id) = 1 then min(blueprint_id) end as blueprint_id,
        bool_or(source = 'cau_0_3_12') as cau_confirmed
    from upload_evidence
    where dependency_state = 'match'
    group by all
), historical as (
    select selection_id, request_hash, output_prefab_guid, upload_setting_id, platform,
        case when count(distinct blueprint_id) = 1 then min(blueprint_id) end as blueprint_id
    from upload_evidence group by all
), stopped as (
    select i.selection_id, e.request_hash, i.symptom, i.issue_id
    from {{ ref('mart_issues') }} i
    join {{ ref('stg_local__events') }} e on e.event_id = i.last_event_id
    where i.state = 'open' and i.stage = 'kaihen' and i.event_type in ('error', 'crash')
    qualify row_number() over (
        partition by i.selection_id, e.request_hash order by i.last_seen desc nulls last, i.last_event_id desc
    ) = 1
)
select r.selection_id, r.platform, r.avatar_name,
       case when r.decision = 'accepted' and result.state = 'cau_registered' and (result.current_prefab_sha256 is null or result.current_cau_present is not true) then 'output_missing'
            when r.decision = 'accepted' and result.state = 'cau_registered' and c.blueprint_id is not null
                then case when c.cau_confirmed then 'upload_confirmed_cau' else 'upload_confirmed_manual' end
            when r.decision = 'accepted' and result.state = 'cau_registered' and h.selection_id is not null
                then 'upload_review_required'
            when r.decision = 'accepted' and result.state = 'cau_registered' then 'cau_registered'
            when r.decision = 'accepted' and s.issue_id is not null then 'stopped'
            when r.decision = 'accepted' then 'pending'
            else r.decision end as state,
       result.output_prefab_guid, result.upload_setting_id,
       case when r.decision = 'accepted' and result.state = 'cau_registered' and result.current_prefab_sha256 is null
                then 'Generated prefab or matching GUID is missing. Preserve the recorded output and reconcile in Unity.'
            when r.decision = 'accepted' and result.state = 'cau_registered' and result.current_cau_present is not true
                then 'Recorded CAU setting or its meta is missing. Reconcile in Unity before uploading.'
            when r.decision = 'accepted' and result.state = 'cau_registered' and c.blueprint_id is null and h.selection_id is not null
                then 'Prior upload exists; current prefab or dependencies changed or are unverified. Review in Unity before uploading.'
            when r.decision = 'accepted' and result.state is distinct from 'cau_registered' then s.symptom end as stop_reason,
       case when r.decision = 'accepted' and result.state = 'cau_registered' then coalesce(c.blueprint_id, h.blueprint_id) end as blueprint_id
from requests r
left join {{ ref('stg_local__results') }} result
  on r.selection_id = result.selection_id and r.request_hash = result.request_hash
left join confirmed c on c.selection_id = r.selection_id and c.request_hash = r.request_hash
    and c.platform = r.platform and c.output_prefab_guid = result.output_prefab_guid
    and c.upload_setting_id = result.upload_setting_id and c.prefab_sha256 = result.current_prefab_sha256
left join historical h on h.selection_id = r.selection_id and h.request_hash = r.request_hash
    and h.platform = r.platform and h.output_prefab_guid = result.output_prefab_guid
    and h.upload_setting_id = result.upload_setting_id
left join stopped s on s.selection_id = r.selection_id and s.request_hash = r.request_hash
where not exists (
    select 1 from {{ ref('stg_local__requests') }} s
    where s.decision in ('accepted', 'cancelled') and s.supersedes_selection_id = r.selection_id
)
