with used_pairs as (
    select distinct r.avatar_product_key, item.product_key as item_product_key
    from {{ ref('stg_local__requests') }} r
    join {{ ref('mart_uploads') }} u using (selection_id),
         unnest(r.items) as t(item)
    where u.state in ('cau_registered', 'upload_confirmed_cau', 'upload_confirmed_manual', 'upload_review_required')
), listed as (
    select a.product_key as avatar_product_key, i.product_key as item_product_key,
        c.relation_scope, c.evidence_type,
        case c.evidence_type
            when 'verified_listing_match' then 'VRCatalogue公開データ: 商品掲載との一致確認（Unity適用未確認）'
            else c.evidence_type
        end as evidence,
        c.evidence_source,
        c.source_record_url, c.source_revision,
        c.outfit_listing_url, c.avatar_listing_url,
        pkg.source as item_package_source, pkg.sha256 as item_package_sha256,
        prefab.guid as item_prefab_guid, prefab.path as item_prefab_path,
        case when used.item_product_key is null then false else true end as used_before
    from {{ ref('mart_product_compatibility') }} c
    join {{ ref('mart_products') }} a on a.product_id = c.avatar_product_id
    join {{ ref('mart_products') }} i on i.product_id = c.outfit_product_id
    cross join unnest(i.packages) as t(pkg)
    cross join unnest(pkg.prefabs) as f(prefab)
    left join used_pairs used
      on used.avatar_product_key = a.product_key and used.item_product_key = i.product_key
    where starts_with(a.product_key, 'local:') and a.saved is true and a.selection_role = 'avatar'
      and starts_with(i.product_key, 'local:') and i.saved is true
      and i.selection_role in ('clothing', 'hair', 'accessory', 'item')
      and a.product_key <> i.product_key
      and pkg.inspection_error is null
)
select *, cast(null as varchar) as avatar_prefab_guid,
       'unconfirmed' as applicability
from listed
