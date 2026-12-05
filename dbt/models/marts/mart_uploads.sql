with requests as (
    select r.*, unnest(platforms) as platform
    from {{ ref('stg_local__requests') }} r
)
select r.selection_id, r.platform, r.avatar_name,
       case when r.decision = 'accepted' and result.state = 'cau_registered' then 'cau_registered'
            when r.decision = 'accepted' then 'pending'
            else r.decision end as state,
       result.output_prefab_guid, result.upload_setting_id
from requests r
left join {{ ref('stg_local__results') }} result
  on r.selection_id = result.selection_id and r.request_hash = result.request_hash
where not exists (
    select 1 from {{ ref('stg_local__requests') }} s
    where s.decision = 'accepted' and s.supersedes_selection_id = r.selection_id
)
