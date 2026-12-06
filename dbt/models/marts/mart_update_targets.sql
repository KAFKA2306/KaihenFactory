{{ config(materialized='view') }}

with completed as (
    select u.selection_id, r.avatar_product_key, r.avatar_name, r.saved_at_ns,
           min(u.blueprint_id) as blueprint_id, list(u.platform order by u.platform) as platforms
    from {{ ref('mart_uploads') }} u
    join {{ ref('stg_local__requests') }} r using (selection_id)
    where r.decision = 'accepted' and r.is_current
    group by u.selection_id, r.avatar_product_key, r.avatar_name, r.saved_at_ns
    having bool_and(u.state in ('upload_confirmed_cau', 'upload_confirmed_manual'))
       and count(u.blueprint_id) = count(*) and count(distinct u.blueprint_id) = 1
), latest as (
    select * from completed
    qualify row_number() over (partition by blueprint_id order by saved_at_ns desc nulls last, selection_id desc) = 1
), pending as (
    select r.update_from_selection_id, count(distinct r.selection_id) as pending_updates
    from {{ ref('stg_local__requests') }} r
    join {{ ref('mart_uploads') }} u using (selection_id)
    where r.decision = 'accepted' and r.is_current and r.upload_mode = 'update'
      and u.state not in ('upload_confirmed_cau', 'upload_confirmed_manual', 'cancelled')
    group by r.update_from_selection_id
)
select l.*, coalesce(p.pending_updates, 0) as pending_updates
from latest l
left join pending p on p.update_from_selection_id = l.selection_id
