{{ config(materialized='table') }}

with saved_rules as (
    select
        coalesce(nullif(trim(rule_id), ''), '') as rule_id,
        coalesce(nullif(trim(avatar_product_key), ''), '') as avatar_product_key,
        lower(coalesce(nullif(trim(avatar_prefab_guid), ''), '')) as avatar_prefab_guid,
        coalesce(nullif(trim(item_product_key), ''), '') as item_product_key,
        lower(coalesce(nullif(trim(item_prefab_guid), ''), '')) as item_prefab_guid,
        strip_base_clothing,
        mod_base_remove_objects,
        mod_base_keep_objects,
        remove_objects,
        item_remove_objects,
        coalesce(
            overrides,
            cast([] as struct(kind varchar, target_path varchar, name varchar, value double, enabled boolean, rgba double[])[])
        ) as overrides,
        floor_adjust_offset,
        coalesce(note, '') as note,
        case
            when lower(coalesce(nullif(trim(source), ''), 'user_saved')) = 'history_promoted' then 'history_promoted'
            else 'user_saved'
        end as source,
        coalesce(updated_at, '') as updated_at,
        cast(0 as bigint) as recency_ns,
        case
            when lower(coalesce(nullif(trim(source), ''), 'user_saved')) = 'history_promoted' then 1
            else 0
        end as source_priority
    from {{ ref('stg_local__combination_rules') }}
    where (coalesce(nullif(trim(avatar_product_key), ''), '') <> '' or coalesce(nullif(trim(avatar_prefab_guid), ''), '') <> '')
      and (coalesce(nullif(trim(item_product_key), ''), '') <> '' or coalesce(nullif(trim(item_prefab_guid), ''), '') <> '')
),
successful_uploads as (
    select
        selection_id,
        bool_or(state in ('upload_confirmed_cau', 'upload_confirmed_manual')) as upload_confirmed,
        bool_or(state in ('cau_registered', 'upload_confirmed_cau', 'upload_confirmed_manual')) as build_succeeded
    from {{ ref('mart_uploads') }}
    where coalesce(visual_qa_status, '') <> 'failed'
    group by selection_id
),
history_candidates as (
    select
        'history:' || lower(coalesce(nullif(trim(r.avatar_prefab_guid), ''), r.avatar_product_key, ''))
            || '__' || lower(coalesce(nullif(trim(item.prefab_guid), ''), item.product_key, '')) as rule_id,
        coalesce(nullif(trim(r.avatar_product_key), ''), '') as avatar_product_key,
        lower(coalesce(nullif(trim(r.avatar_prefab_guid), ''), '')) as avatar_prefab_guid,
        coalesce(nullif(trim(item.product_key), ''), '') as item_product_key,
        lower(coalesce(nullif(trim(item.prefab_guid), ''), '')) as item_prefab_guid,
        r.strip_base_clothing,
        r.mod_base_remove_objects,
        r.mod_base_keep_objects,
        r.remove_objects,
        item.remove_objects as item_remove_objects,
        coalesce(
            r.overrides,
            cast([] as struct(kind varchar, target_path varchar, name varchar, value double, enabled boolean, rgba double[])[])
        ) as overrides,
        r.floor_adjust_offset,
        case
            when u.upload_confirmed then 'アップロード確認済み履歴から自動昇格 (' || r.selection_id || ')'
            else 'CAU登録済み履歴から自動昇格 (' || r.selection_id || ')'
        end as note,
        'history_promoted' as source,
        coalesce(cast(r.saved_at_ns as varchar), '') as updated_at,
        coalesce(r.saved_at_ns, 0) as recency_ns,
        1 as source_priority,
        u.upload_confirmed,
        r.selection_id
    from {{ ref('stg_local__requests') }} r
    join successful_uploads u on u.selection_id = r.selection_id and u.build_succeeded
    cross join unnest(coalesce(r.items, [])) as t(item)
    where r.decision = 'accepted'
      and (coalesce(nullif(trim(r.avatar_product_key), ''), '') <> '' or coalesce(nullif(trim(r.avatar_prefab_guid), ''), '') <> '')
      and (coalesce(nullif(trim(item.product_key), ''), '') <> '' or coalesce(nullif(trim(item.prefab_guid), ''), '') <> '')
      and (
          coalesce(len(r.overrides), 0) > 0
          or coalesce(len(r.remove_objects), 0) > 0
          or coalesce(len(item.remove_objects), 0) > 0
          or r.floor_adjust_offset is not null
          or (
              r.strip_base_clothing is not null
              and (coalesce(len(r.mod_base_remove_objects), 0) > 0 or coalesce(len(r.mod_base_keep_objects), 0) > 0)
          )
      )
    qualify row_number() over (
        partition by
            coalesce(nullif(trim(r.avatar_product_key), ''), ''),
            lower(coalesce(nullif(trim(r.avatar_prefab_guid), ''), '')),
            coalesce(nullif(trim(item.product_key), ''), ''),
            lower(coalesce(nullif(trim(item.prefab_guid), ''), ''))
        order by u.upload_confirmed desc, r.saved_at_ns desc nulls last, r.selection_id desc
    ) = 1
),
combined as (
    select
        rule_id, avatar_product_key, avatar_prefab_guid, item_product_key, item_prefab_guid,
        strip_base_clothing, mod_base_remove_objects, mod_base_keep_objects,
        remove_objects, item_remove_objects, overrides, floor_adjust_offset,
        note, source, updated_at, recency_ns, source_priority
    from saved_rules
    union all
    select
        rule_id, avatar_product_key, avatar_prefab_guid, item_product_key, item_prefab_guid,
        strip_base_clothing, mod_base_remove_objects, mod_base_keep_objects,
        remove_objects, item_remove_objects, overrides, floor_adjust_offset,
        note, source, updated_at, recency_ns, source_priority
    from history_candidates
),
deduped as (
    select
        *,
        case
            when avatar_prefab_guid <> '' and item_prefab_guid <> '' then 4
            when avatar_prefab_guid = '' and avatar_product_key <> '' and item_prefab_guid <> '' then 3
            when avatar_prefab_guid <> '' and item_prefab_guid = '' and item_product_key <> '' then 2
            else 1
        end as specificity_rank
    from combined
    qualify row_number() over (
        partition by avatar_product_key, avatar_prefab_guid, item_product_key, item_prefab_guid
        order by source_priority asc, recency_ns desc, updated_at desc, rule_id asc
    ) = 1
)
select
    rule_id,
    avatar_product_key,
    avatar_prefab_guid,
    item_product_key,
    item_prefab_guid,
    strip_base_clothing,
    mod_base_remove_objects,
    mod_base_keep_objects,
    remove_objects,
    item_remove_objects,
    overrides,
    floor_adjust_offset,
    note,
    source,
    updated_at,
    specificity_rank
from deduped
order by specificity_rank desc, source_priority asc, updated_at desc, rule_id asc
