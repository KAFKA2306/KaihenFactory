select
    r.selection_id,
    r.decision,
    r.origin,
    r.saved_at_ns,
    r.avatar_name,
    r.avatar_product_key,
    coalesce(nullif(trim(r.avatar_display_name), ''), nullif(ap.name, ''), r.avatar_product_key) as avatar_display_name,
    ap.image_uri as avatar_image_uri,
    r.avatar_prefab_guid,
    r.avatar_package,
    r.items,
    case when coalesce(len(r.items), 0) > 0 then r.items[1].product_key end as item_product_key,
    coalesce(
        case when coalesce(len(r.items), 0) > 0 then nullif(trim(r.items[1].display_name), '') end,
        nullif(ip.name, ''),
        case when coalesce(len(r.items), 0) > 0 then r.items[1].product_key end,
        '衣装名未確認'
    ) as item_display_name,
    ip.image_uri as thumbnail_uri,
    r.fit_mode,
    r.source_character,
    r.target_character,
    r.profile_id,
    r.platforms,
    r.visibility,
    r.upload_mode,
    r.overrides,
    r.remove_objects,
    r.floor_adjust_offset,
    r.strip_base_clothing,
    r.mod_base_remove_objects,
    r.mod_base_keep_objects,
    r.proposal_key,
    coalesce(r.proposal_score, 0.0) as proposal_score,
    coalesce(r.conversion_required, false) as conversion_required,
    coalesce(r.actionable_now, false) as actionable_now,
    coalesce(r.caveats, []) as caveats,
    r.proposal_reason,
    r.condition_hash
from {{ ref('stg_local__requests') }} r
left join {{ ref('mart_products') }} ap on ap.product_key = r.avatar_product_key
left join {{ ref('mart_products') }} ip
  on ip.product_key = case when coalesce(len(r.items), 0) > 0 then r.items[1].product_key end
where r.is_current is true
  and r.decision in ('proposed', 'rejected')
  and r.external_product_id is null
order by (r.decision = 'proposed') desc, coalesce(r.proposal_score, 0.0) desc, r.saved_at_ns desc nulls last, r.selection_id
