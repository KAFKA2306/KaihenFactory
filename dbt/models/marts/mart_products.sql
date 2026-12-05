with successful as (
    select r.*
    from {{ ref('stg_local__requests') }} r
    join {{ ref('mart_uploads') }} u using (selection_id)
    where r.decision = 'accepted' and u.platform = 'windows'
      and u.state in ('upload_confirmed_manual', 'upload_confirmed_cau')
), bindings as (
    select avatar_product_key as product_key, avatar_prefab_guid as guid, avatar_package as package, 'avatar' as role
    from successful
    union all
    select item.product_key, item.prefab_guid, item.package, 'item'
    from successful, unnest(items) as t(item)
), current_bindings as (
    select distinct b.product_key, b.role, b.guid, b.package.source as source, b.package.sha256 as sha256
    from bindings b
    join {{ ref('stg_booth__packages') }} p
      on p.product_key = b.product_key and p.source = b.package.source and p.sha256 = b.package.sha256
    cross join unnest(p.prefabs) as t(prefab)
    where p.inspection_error is null and prefab.guid = b.guid
), preferred as (
    select product_key, role, case when count(*) = 1 then first(struct_pack(guid := guid, source := source, sha256 := sha256)) end as binding
    from current_bindings group by product_key, role
)
select p.*, a.binding as previous_avatar, i.binding as previous_item
from {{ ref('stg_booth__products') }} p
left join preferred a on a.product_key = p.product_key and a.role = 'avatar'
left join preferred i on i.product_key = p.product_key and i.role = 'item'
where not (
    starts_with(p.product_key, 'booth:')
    and exists (
        select 1 from {{ ref('stg_booth__products') }} owned
        where starts_with(owned.product_key, 'local:')
          and owned.product_id = p.product_id
          and owned.purchased is true
    )
)
